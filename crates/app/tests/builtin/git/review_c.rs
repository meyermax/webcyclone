//! The findings of the independent review C of stage 3 (`docs/plans/stage-3/review-c-findings.md`, decisions in
//! `docs/decisions/0064-review-c-fixes.md`) on real repositories in temporary directories, with the `git` of
//! the test: each test is the probe of the review that found the defect, with what must hold instead.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use webcyclone_builtin_git::commit::Said;
use webcyclone_core::{api::commands::Argument, testing::wait};

use super::{
    branching::start_in,
    support::{Fixture, Running, Start, write},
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

fn wait_for(path: &Path, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !path.exists() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// What `git` writes, both outputs, whether it succeeds or not, on one line.
fn says(fixture: &Fixture, root: &Path, arguments: &[&str]) -> String {
    let output = fixture.git_output(root, arguments);
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
    .trim()
    .replace('\n', " | ")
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

fn clone_of(fixture: &Fixture, origin: &Path, name: &str) -> PathBuf {
    let work = fixture.path(name);
    fixture.git(
        &fixture.top,
        &[
            "clone",
            "-q",
            origin.to_str().unwrap(),
            work.to_str().unwrap(),
        ],
    );
    work
}

/// GIT-2, REL-1 (finding 6): a commit whose hook does not end is stopped after the question; the window Commit
/// is free again — the next Commit and Commit and Push work.
#[test]
fn git2_rel1_a_stopped_commit_leaves_the_window_commit_free() {
    let fixture = Fixture::new();
    let root = fixture.repository("stopped");
    let started = fixture.path("hook-started");
    fixture.hook(
        &root,
        "pre-commit",
        &format!("touch '{}'\nsleep 60", started.display()),
    );
    write(&root.join("a.txt"), "a changed\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    running.git.commit().set_message("first try".into());
    let call = running
        .host
        .calls
        .run_command("git.commit", Vec::new())
        .unwrap();
    wait(call).unwrap();
    wait_for(&started, "the hook did not start");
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
    std::fs::remove_file(root.join(".git/hooks/pre-commit")).unwrap();
    running
        .confirmed("git.confirm-stop", vec![Argument::new("operation", "1")])
        .unwrap();
    assert!(
        running
            .told()
            .iter()
            .any(|told| told.starts_with("git.stopped:")),
        "the commit was stopped"
    );
    assert!(
        !running.git.commit().lock().busy,
        "the window Commit stays busy after a stopped commit: Commit, Cmd+K and Commit and Push do nothing"
    );
    assert!(
        running.host.services.background.finishing().0.is_empty(),
        "the stopped operation still says that it changes the files: a project that closes would wait for it"
    );
    let said = commit(&running, "second try");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(
        fixture.git(&root, &["log", "-1", "--format=%s"]),
        "second try"
    );
}

/// What the history of a working tree is, for comparing a pull of the application with `git pull`: the subjects
/// of the commits, the merges with the same message whoever made them, and the files of HEAD.
fn history(fixture: &Fixture, root: &Path) -> (String, String) {
    let subjects = says(fixture, root, &["log", "--format=%s", "--topo-order"]);
    let subjects = subjects
        .split(" | ")
        .map(
            |subject| match subject.starts_with("Merge ") && subject.contains("origin") {
                // `git pull` names the address, the two phases the tracking branch (question 3 of 0062).
                true => "Merge of the upstream",
                false => subject,
            },
        )
        .collect::<Vec<_>>()
        .join(" | ");
    (
        subjects,
        says(fixture, root, &["ls-tree", "-r", "--name-only", "HEAD"]),
    )
}

/// GIT-5 (findings 4 of the review C and 3 of the review A): Update Project does what `git pull` of the user does,
/// with `pull.rebase` false, true, `merges` and `interactive`, also after the owner of the upstream dropped a
/// commit by a force push: `git pull` finds the fork point in the journal of `origin/main` and leaves the dropped
/// commit out, and so does the application. Each mode is a pair of clones of the same state: one pulled in a
/// terminal, one by the application.
#[test]
fn git5_update_project_is_git_pull_also_after_a_force_push() {
    let fixture = Fixture::new();
    let seed = fixture.repository("seed");
    let origin = bare(&fixture, &seed, "origin.git");
    let owner = clone_of(&fixture, &origin, "owner");
    fixture.commit(
        &owner,
        "secret.txt",
        "password=hunter2\n",
        "B: add the secret",
    );
    fixture.commit(&owner, "c.txt", "c\n", "C: work");
    fixture.git(&owner, &["push", "-q", "origin", "main"]);
    let modes = ["false", "true", "merges", "interactive"];
    let mut pairs = Vec::new();
    for mode in modes {
        let pair: Vec<PathBuf> = ["terminal", "application"]
            .into_iter()
            .map(|who| {
                let work = clone_of(&fixture, &origin, &format!("{mode}-{who}"));
                fixture.git(&work, &["config", "pull.rebase", mode]);
                fixture.commit(&work, "l.txt", "local\n", "L: local work");
                if mode == "merges" {
                    fixture.git(&work, &["switch", "-q", "-c", "topic"]);
                    fixture.commit(&work, "t.txt", "topic\n", "T: on a topic");
                    fixture.git(&work, &["switch", "-q", "main"]);
                    fixture.git(
                        &work,
                        &["merge", "-q", "--no-ff", "-m", "Merge the topic", "topic"],
                    );
                }
                work
            })
            .collect();
        pairs.push(pair);
    }
    // The owner drops B and pushes C again on A.
    fixture.git(&owner, &["reset", "-q", "--hard", "HEAD~2"]);
    fixture.commit(&owner, "c.txt", "c\n", "C: work");
    fixture.git(&owner, &["push", "-q", "-f", "origin", "main"]);
    for (mode, pair) in modes.iter().zip(&pairs) {
        let (terminal, application) = (&pair[0], &pair[1]);
        fixture.git(terminal, &["pull", "-q", "--no-edit"]);
        let running = start_in(&fixture, application, Start::default());
        running.command("git.pull", Vec::new()).unwrap();
        let told = running.told();
        assert!(
            told.iter().any(|told| told.starts_with("git.pulled:")),
            "pull.rebase={mode}: {told:?}"
        );
        let expected = history(&fixture, terminal);
        // A merge keeps what the branch had; a rebase leaves out what the upstream dropped.
        assert_eq!(
            expected.1.contains("secret.txt"),
            *mode == "false",
            "pull.rebase={mode}: what git pull did: {expected:?}"
        );
        assert_eq!(
            history(&fixture, application),
            expected,
            "pull.rebase={mode}: Update Project is not what git pull does: the commit the upstream dropped came back?"
        );
        assert_eq!(says(&fixture, application, &["status", "--porcelain"]), "");
    }
}

/// GIT-5 (finding 11): a branch made by New Branch from `origin/main` has no upstream until its first push; Update
/// Project says that it is not on the remote yet and that Push makes the upstream, without advice that would not
/// work. A branch that is on the remote but not tracked gets the advice to set it, which works.
#[test]
fn git5_update_project_of_a_branch_not_pushed_yet_says_what_to_do() {
    let fixture = Fixture::new();
    let seed = fixture.repository("seed");
    let origin = bare(&fixture, &seed, "origin.git");
    let work = clone_of(&fixture, &origin, "work");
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
    let _ = running.told();
    running.command("git.pull", Vec::new()).unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with("git.not-pushed-yet:")
            && told.contains("not on origin yet")
            && told.contains("Push it first"),
        "{told}"
    );
    assert!(
        !told.contains("set-upstream-to"),
        "advice that would not work: {told}"
    );
    // On the server, not tracked: the advice works.
    fixture.git(&work, &["push", "-q", "origin", "feature"]);
    running.command("git.fetch", Vec::new()).unwrap();
    let _ = running.told();
    running.command("git.pull", Vec::new()).unwrap();
    let told = running.the_told();
    let advice = "git branch --set-upstream-to=origin/feature";
    assert!(told.contains(advice), "{told}");
    fixture.git(&work, &["branch", "--set-upstream-to=origin/feature"]);
}

/// What a push of the application must do, against `git push --dry-run` of the same state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expected {
    /// Exactly the references that `git push` would push.
    AsGit,
    /// `git push` refuses; the application too, in its words, and nothing moves.
    Refused,
    /// `git push` refuses, and the rule of docs/decisions/0062 sends the branch to the branch of its name on the
    /// remote, which becomes its upstream (question 2 of 0062).
    OwnNameWithUpstream,
    /// `push.default=matching`: the current branch only, as 0062 says (`git push` sends every matching one).
    CurrentOnly,
}

/// The branches of the bare repositories of a test, `<repository> <branch> <commit>`.
fn servers(fixture: &Fixture, bares: &[(&str, &PathBuf)]) -> Vec<String> {
    let mut all = Vec::new();
    for (name, bare) in bares {
        let listed = says(
            fixture,
            bare,
            &[
                "for-each-ref",
                "--format=%(refname) %(objectname)",
                "refs/heads",
            ],
        );
        for line in listed.split(" | ").filter(|line| !line.is_empty()) {
            all.push(format!("{name} {line}"));
        }
    }
    all.sort();
    all
}

/// GIT-5 (findings 8 and 10 of the review C, 1 of the review A): Push of the application against `git push
/// --dry-run --porcelain` of the same state, for the configurations of the probe of the review: where `git push`
/// goes the application goes, with a refspec of the remote (a review server) too; where `git push` refuses the
/// application refuses in its words, except where 0062 decided otherwise.
#[test]
fn git5_a_push_is_git_push_in_every_configuration_of_the_review() {
    type Prepare = fn(&Fixture, &Path, &PathBuf);
    let cases: [(&str, Prepare, Expected); 15] = [
        ("simple, main", |_, _, _| {}, Expected::AsGit),
        (
            "simple, an upstream of another name",
            |f, w, _| {
                f.git(w, &["switch", "-q", "-c", "feature", "origin/main"]);
            },
            Expected::OwnNameWithUpstream,
        ),
        (
            "current",
            |f, w, _| {
                f.git(w, &["config", "push.default", "current"]);
                f.git(w, &["switch", "-q", "-c", "feature", "origin/main"]);
            },
            Expected::AsGit,
        ),
        (
            "upstream",
            |f, w, _| {
                f.git(w, &["config", "push.default", "upstream"]);
                f.git(w, &["switch", "-q", "-c", "feature", "origin/main"]);
            },
            Expected::AsGit,
        ),
        (
            "matching",
            |f, w, _| {
                f.git(w, &["config", "push.default", "matching"]);
                f.git(
                    w,
                    &["switch", "-q", "-c", "other", "--track", "origin/other"],
                );
                f.commit(w, "o.txt", "o\n", "other ahead");
                f.git(w, &["switch", "-q", "main"]);
            },
            Expected::CurrentOnly,
        ),
        (
            "nothing",
            |f, w, _| {
                f.git(w, &["config", "push.default", "nothing"]);
            },
            Expected::Refused,
        ),
        (
            "remote.pushDefault",
            |f, w, _| {
                f.git(w, &["config", "remote.pushDefault", "fork"]);
            },
            Expected::AsGit,
        ),
        (
            "branch.main.pushRemote over remote.pushDefault",
            |f, w, _| {
                f.git(w, &["config", "remote.pushDefault", "origin"]);
                f.git(w, &["config", "branch.main.pushRemote", "fork"]);
            },
            Expected::AsGit,
        ),
        (
            "upstream in a triangle",
            |f, w, _| {
                f.git(w, &["config", "push.default", "upstream"]);
                f.git(w, &["config", "remote.pushDefault", "fork"]);
            },
            Expected::Refused,
        ),
        (
            "simple, no upstream",
            |f, w, _| {
                f.git(w, &["switch", "-q", "-c", "lonely"]);
            },
            Expected::OwnNameWithUpstream,
        ),
        (
            "push.autoSetupRemote, no upstream",
            |f, w, _| {
                f.git(w, &["config", "push.autoSetupRemote", "true"]);
                f.git(w, &["switch", "-q", "-c", "lonely"]);
            },
            Expected::AsGit,
        ),
        (
            "remote.origin.pushurl",
            |f, w, mirror| {
                f.git(
                    w,
                    &["config", "remote.origin.pushurl", mirror.to_str().unwrap()],
                );
            },
            Expected::AsGit,
        ),
        (
            "a branch with a slash and Cyrillic",
            |f, w, _| {
                f.git(w, &["push", "-q", "origin", "main:feature/фича"]);
                f.git(w, &["fetch", "-q", "origin"]);
                f.git(w, &["switch", "-q", "feature/фича"]);
            },
            Expected::AsGit,
        ),
        (
            "an upstream on the fork only",
            |f, w, _| {
                f.git(w, &["branch", "-q", "--set-upstream-to", "fork/main"]);
            },
            Expected::AsGit,
        ),
        (
            "remote.origin.push of a review server",
            |f, w, _| {
                f.git(
                    w,
                    &[
                        "config",
                        "remote.origin.push",
                        "refs/heads/main:refs/heads/for-review",
                    ],
                );
            },
            Expected::AsGit,
        ),
    ];
    for (name, prepare, expected) in cases {
        let fixture = Fixture::new();
        let seed = fixture.repository("seed");
        fixture.git(&seed, &["branch", "other"]);
        let origin = bare(&fixture, &seed, "origin.git");
        let fork = bare(&fixture, &seed, "fork.git");
        let mirror = bare(&fixture, &seed, "mirror.git");
        let work = clone_of(&fixture, &origin, "work");
        fixture.git(&work, &["remote", "add", "fork", fork.to_str().unwrap()]);
        fixture.git(&work, &["fetch", "-q", "fork"]);
        prepare(&fixture, &work, &mirror);
        let branch = fixture.head(&work);
        fixture.commit(&work, "pushed.txt", "pushed\n", "pushed");
        let bares = [("origin", &origin), ("fork", &fork), ("mirror", &mirror)];
        let before = servers(&fixture, &bares);
        // What `git push` would push: `<repository> <reference>`.
        let dry = fixture.git_output(&work, &["push", "--dry-run", "--porcelain"]);
        let mut would = Vec::new();
        let mut to = "";
        for line in String::from_utf8_lossy(&dry.stdout).lines() {
            if let Some(url) = line.strip_prefix("To ") {
                to = bares
                    .iter()
                    .find(|(_, bare)| url.trim_end_matches('/') == bare.to_str().unwrap())
                    .map_or("?", |(name, _)| name);
            } else if let Some((_, reference)) =
                line.split('\t').nth(1).and_then(|r| r.split_once(':'))
            {
                would.push(format!("{to} {reference}"));
            }
        }
        would.sort();
        let upstream_before = says(&fixture, &work, &["rev-parse", "--abbrev-ref", "@{u}"]);
        let running = start_in(&fixture, &work, Start::default());
        running.command("git.push-now", Vec::new()).unwrap();
        let told = running.told();
        let after = servers(&fixture, &bares);
        let mut moved: Vec<String> = after
            .iter()
            .filter(|line| !before.contains(line))
            .map(|line| line.rsplit_once(' ').unwrap().0.to_owned())
            .collect();
        moved.sort();
        let upstream_after = says(&fixture, &work, &["rev-parse", "--abbrev-ref", "@{u}"]);
        let what = format!(
            "{name}: git push --dry-run {would:?}, the application {moved:?}, told {told:?}"
        );
        match expected {
            Expected::AsGit => {
                assert!(dry.status.success(), "{what}");
                assert_eq!(moved, would, "{what}");
                assert!(
                    told.iter().any(|told| told.starts_with("git.pushed")),
                    "{what}"
                );
            }
            Expected::Refused => {
                assert!(!dry.status.success(), "{what}");
                assert_eq!(moved, Vec::<String>::new(), "{what}");
                let git_says = String::from_utf8_lossy(&dry.stderr);
                let first = git_says
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .trim_start_matches("fatal: ");
                assert!(
                    told.iter().any(|told| told.contains(first)),
                    "{what}: not in the words of git, {first:?}"
                );
            }
            Expected::OwnNameWithUpstream => {
                assert_eq!(moved, [format!("origin refs/heads/{branch}")], "{what}");
                assert_eq!(upstream_after, format!("origin/{branch}"), "{what}");
            }
            Expected::CurrentOnly => {
                assert_eq!(moved, ["origin refs/heads/main"], "{what}");
                assert_eq!(upstream_after, upstream_before, "{what}");
            }
        }
        // `push.autoSetupRemote`: git sets the upstream itself.
        let git_sets_upstream = format!(
            "{}{}",
            String::from_utf8_lossy(&dry.stdout),
            String::from_utf8_lossy(&dry.stderr)
        )
        .contains("Would set upstream");
        if git_sets_upstream {
            assert_eq!(upstream_after, format!("origin/{branch}"), "{what}");
        } else if expected != Expected::OwnNameWithUpstream {
            assert_eq!(
                upstream_after, upstream_before,
                "{what}: the upstream is the user's"
            );
        }
    }
}

/// The keys of the groups of a file as the tab of its difference reads them, and what the tab tells the window.
fn the_tab_reads(running: &Running, path: &str) -> Vec<webcyclone_builtin_git::commit::GroupKey> {
    use webcyclone_builtin_git::{
        commit::group_keys,
        diff::{self, DiffKey, Difference},
    };
    let sides = wait(diff::source(&running.git).read(&DiffKey::for_commit(path))).unwrap();
    let keys = group_keys(&Difference::new(sides.old, sides.new));
    running.git.commit().seen_groups(path, &keys);
    keys
}

fn leave_out(running: &Running, path: &str, group: usize) {
    let keys = the_tab_reads(running, path);
    running
        .git
        .commit()
        .set_group(path, &keys, keys[group], false);
}

/// GIT-2 (finding 2): a debug line left out stays out of the commits after the group above it, which adds lines,
/// is committed — the tab of the difference, where the group was left out, is open and reads the file again
/// against the new HEAD.
#[test]
fn git2_a_group_left_out_stays_out_after_a_commit_of_the_group_above_it() {
    let fixture = Fixture::new();
    let root = fixture.repository("above");
    write(&root.join("a.txt"), "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n");
    write(&root.join("c.txt"), "c\n");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "ten"]);
    write(
        &root.join("a.txt"),
        "A1\nA2\nA3\n1\n2\n3\n4\n5\n6\n7\n8\nconsole.log('debug')\n9\n10\n",
    );
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    leave_out(&running, "a.txt", 1);
    let said = commit(&running, "A");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    running.settled();
    the_tab_reads(&running, "a.txt");
    write(&root.join("c.txt"), "c changed\n");
    running.settled();
    changes_become(&running, &["a.txt Modified", "c.txt Modified"]);
    let said = commit(&running, "next, c only");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(
        says(
            &fixture,
            &root,
            &["show", "--name-only", "--format=", "HEAD"]
        ),
        "c.txt",
        "the debug line left out went into the next commit"
    );
    assert!(!says(&fixture, &root, &["show", "HEAD:a.txt"]).contains("debug"));
}

/// GIT-2 (finding 9): a group left out and a chosen one become one by an edit of the line between them; the commit
/// does not decide: it refuses with the reason, the difference of the file opens, and after the user chose the
/// group the commit takes it.
#[test]
fn git2_a_left_out_group_joined_with_a_chosen_one_is_chosen_again_by_the_user() {
    let fixture = Fixture::new();
    let root = fixture.repository("joined");
    write(&root.join("a.txt"), "1\n2\n3\n4\n5\n6\n7\n");
    write(&root.join("c.txt"), "c\n");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "seven"]);
    write(
        &root.join("a.txt"),
        "1\n2\n3\nconsole.log('debug')\n4\nFIVE\n6\n7\n",
    );
    write(&root.join("c.txt"), "c changed\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified", "c.txt Modified"]);
    leave_out(&running, "a.txt", 0);
    write(
        &root.join("a.txt"),
        "1\n2\n3\nconsole.log('debug')\nFOUR\nFIVE\n6\n7\n",
    );
    running.settled();
    let _ = running.host.take_log();
    let said = commit(&running, "fix five");
    match &said {
        Some(Said::Refused(failure)) => assert_eq!(
            failure.reason,
            webcyclone_builtin_git::failure::Reason::GroupsChanged {
                files: vec!["a.txt".into()]
            }
        ),
        other => panic!(
            "the commit decided for the user: {other:?}; HEAD has {}",
            says(&fixture, &root, &["show", "--stat", "--format=%s", "HEAD"])
        ),
    }
    assert_eq!(fixture.git(&root, &["log", "-1", "--format=%s"]), "seven");
    assert!(
        running
            .host
            .take_log()
            .iter()
            .any(|line| line.starts_with("open-view git.diff") && line.contains("a.txt")),
        "the difference of the file opens"
    );
    // The user chooses the group in the tab: the commit takes it.
    let keys = the_tab_reads(&running, "a.txt");
    assert_eq!(keys.len(), 1);
    running
        .git
        .commit()
        .set_group("a.txt", &keys, keys[0], true);
    let said = commit(&running, "fix five");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert!(says(&fixture, &root, &["show", "HEAD:a.txt"]).contains("FIVE"));
}

/// What the application waits for before the project closes, as `finishing::first` takes it: the tasks that
/// change the files and the processes that do; and the future of their end.
fn finishing(running: &Running) -> (Vec<String>, impl std::future::Future<Output = ()>) {
    let (tasks, tasks_end) = running.host.services.background.finishing();
    let (processes, processes_end) = running.processes.finishing();
    let doing = tasks
        .iter()
        .chain(&processes)
        .map(|marked| format!("{} {}", marked.plugin, marked.doing.key))
        .collect();
    (doing, async move {
        tasks_end.await;
        processes_end.await;
    })
}

fn the_index_is_set(fixture: &Fixture, root: &Path, what: &str) {
    let status = says(fixture, root, &["status", "--porcelain"]);
    assert!(
        !status.contains("MM") && !status.starts_with("M ") && !status.contains(" | M "),
        "{what}: the real index has the files of before the commit, `{status}`: the next git commit in a \
         terminal would undo the commit of the window"
    );
}

/// REL-1, GIT-2 (finding 1): the user closes the project while the window Commit commits (a hook of 2 s): the
/// application waits for the whole commit — `git commit`, the reads after it and the setting of the real index —
/// not for one process, and the next `git commit` in a terminal keeps the commit of the window.
#[test]
fn rel1_git2_a_project_that_closes_waits_for_the_whole_commit() {
    let fixture = Fixture::new();
    let root = fixture.repository("waits");
    write(&root.join("b.txt"), "b\n");
    fixture.git(&root, &["add", "b.txt"]);
    fixture.git(&root, &["commit", "-q", "-m", "b"]);
    let started = fixture.path("hook-started");
    fixture.hook(
        &root,
        "pre-commit",
        &format!("touch '{}'\nsleep 2", started.display()),
    );
    write(&root.join("a.txt"), "a changed in the window\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    running.git.commit().set_message("window".into());
    let call = running
        .host
        .calls
        .run_command("git.commit", Vec::new())
        .unwrap();
    wait(call).unwrap();
    wait_for(&started, "the hook did not start");
    let (doing, ended) = finishing(&running);
    assert!(
        doing.contains(&"git progress.commit".to_owned()),
        "the commit is waited for, and says what it does: {doing:?}"
    );
    wait(ended);
    running.host.registry.unregister("git").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(fixture.git(&root, &["log", "-1", "--format=%s"]), "window");
    the_index_is_set(&fixture, &root, "the wait ended before the commit did");
    assert!(
        !root
            .join(".git")
            .join(webcyclone_builtin_git::repair::MARKER)
            .exists()
    );
}

/// A plugin whose `git` waits before a run of `diff-tree`, the first read after `git commit` of the window: so
/// the project can close between the commit and the setting of the index.
fn start_with_a_slow_read(fixture: &Fixture, root: &Path) -> (Running, PathBuf) {
    let marker = fixture.path("diff-tree-started");
    let wrapper = fixture.path("programs/git");
    super::support::executable(
        &wrapper,
        &format!(
            "#!/bin/sh\ncase \"$*\" in *diff-tree*HEAD) touch '{}'; sleep 2;; esac\nexec git \"$@\"\n",
            marker.display()
        ),
    );
    let running = start_in(
        fixture,
        root,
        Start {
            disk_documents: true,
            git_path: Some(wrapper.to_str().unwrap().to_owned()),
            ..Start::default()
        },
    );
    (running, marker)
}

/// REL-1, GIT-2 (finding 1): the project closed between `git commit` of the window and the setting of the real
/// index, without waiting (the user did not wait, the limit, the system ended the application): the next opening
/// of the project finds the mark in the repository, sets the index and says so; the commit of a terminal after it
/// keeps the commit of the window. Also for the first commit of a repository.
#[test]
fn rel1_git2_a_commit_cut_before_the_index_is_set_is_set_at_the_next_opening() {
    for first in [false, true] {
        let fixture = Fixture::new();
        let root = match first {
            false => fixture.repository("cut"),
            true => {
                let root = fixture.path("cut-first");
                std::fs::create_dir_all(&root).unwrap();
                fixture.git(&root, &["init", "-q", "-b", "main"]);
                root
            }
        };
        write(&root.join("a.txt"), "a changed in the window\n");
        write(&root.join("b.txt"), "b\n");
        if !first {
            fixture.git(&root, &["add", "b.txt"]);
            fixture.git(&root, &["commit", "-q", "-m", "b"]);
        }
        let (running, marker) = start_with_a_slow_read(&fixture, &root);
        let expected = match first {
            false => vec!["a.txt Modified"],
            true => vec!["a.txt Untracked", "b.txt Untracked"],
        };
        changes_become(&running, &expected);
        if first {
            running.git.commit().toggle("section:untracked");
        }
        running.git.commit().set_message("window".into());
        let call = running
            .host
            .calls
            .run_command("git.commit", Vec::new())
            .unwrap();
        wait(call).unwrap();
        wait_for(&marker, "the read after the commit did not start");
        running.host.registry.unregister("git").unwrap();
        std::thread::sleep(Duration::from_millis(2500));
        assert_eq!(fixture.git(&root, &["log", "-1", "--format=%s"]), "window");
        let status = says(&fixture, &root, &["status", "--porcelain"]);
        assert_ne!(
            status, "",
            "first commit {first}: the cut is what the probe of the review made"
        );
        drop(running);
        let again = start_on(&fixture, &root);
        again.operated();
        let told = again.told();
        assert!(
            told.iter()
                .any(|told| told.starts_with("git.index-repaired:")),
            "first commit {first}: the user is told: {told:?}"
        );
        the_index_is_set(&fixture, &root, &format!("first commit {first}"));
        assert_eq!(
            says(&fixture, &root, &["status", "--porcelain"]),
            "",
            "first commit {first}"
        );
        assert!(
            !root
                .join(".git")
                .join(webcyclone_builtin_git::repair::MARKER)
                .exists()
        );
        // The next commit of a terminal keeps the one of the window.
        write(&root.join("c.txt"), "c\n");
        fixture.git(&root, &["add", "c.txt"]);
        fixture.git(&root, &["commit", "-q", "-m", "terminal"]);
        assert_eq!(
            says(
                &fixture,
                &root,
                &["show", "--name-only", "--format=", "HEAD"]
            ),
            "c.txt",
            "first commit {first}"
        );
    }
}

/// GIT-2 (finding 1): a commit cut before `git commit` made one leaves no commit; its mark goes at the next opening
/// without a word, and the index is the user's.
#[test]
fn git2_a_commit_cut_before_it_was_made_leaves_nothing_to_set() {
    let fixture = Fixture::new();
    let root = fixture.repository("before");
    let started = fixture.path("hook-started");
    fixture.hook(
        &root,
        "pre-commit",
        &format!("touch '{}'\nsleep 30", started.display()),
    );
    write(&root.join("a.txt"), "a changed\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    running.git.commit().set_message("window".into());
    let call = running
        .host
        .calls
        .run_command("git.commit", Vec::new())
        .unwrap();
    wait(call).unwrap();
    wait_for(&started, "the hook did not start");
    running.host.registry.unregister("git").unwrap();
    std::thread::sleep(Duration::from_millis(1000));
    std::fs::remove_file(root.join(".git/hooks/pre-commit")).unwrap();
    drop(running);
    let again = start_on(&fixture, &root);
    again.operated();
    assert_eq!(again.told(), Vec::<String>::new());
    assert_eq!(fixture.git(&root, &["log", "-1", "--format=%s"]), "first");
    assert_eq!(says(&fixture, &root, &["status", "--porcelain"]), "M a.txt");
    assert!(
        !root
            .join(".git")
            .join(webcyclone_builtin_git::repair::MARKER)
            .exists()
    );
}

/// REL-1 (findings 1 and 6): the task of the operations says it changes the files only while an operation that
/// writes runs: during the push of Commit and Push, which follows the commit in the same task, a project that closes
/// does not wait (the push is cancelled at once, as before).
#[test]
fn rel1_the_push_after_a_commit_is_not_waited_for() {
    let fixture = Fixture::new();
    let seed = fixture.repository("seed");
    let origin = bare(&fixture, &seed, "origin.git");
    let work = clone_of(&fixture, &origin, "work");
    let pushing = fixture.path("push-started");
    let wrapper = fixture.path("programs/git");
    super::support::executable(
        &wrapper,
        &format!(
            "#!/bin/sh\ncase \"$*\" in *\" push \"*) touch '{}'; sleep 3;; esac\nexec git \"$@\"\n",
            pushing.display()
        ),
    );
    write(&work.join("a.txt"), "a changed\n");
    let running = start_in(
        &fixture,
        &work,
        Start {
            disk_documents: true,
            git_path: Some(wrapper.to_str().unwrap().to_owned()),
            ..Start::default()
        },
    );
    changes_become(&running, &["a.txt Modified"]);
    running.git.commit().set_message("and push".into());
    let call = running
        .host
        .calls
        .run_command("git.commit-and-push", Vec::new())
        .unwrap();
    wait(call).unwrap();
    wait_for(&pushing, "the push did not start");
    let (doing, _) = finishing(&running);
    assert_eq!(
        doing,
        Vec::<String>::new(),
        "the commit is over, the push only sends: nothing to wait for before the project closes"
    );
    running.operated();
}

/// GIT-4, REL-1 (review C of stage 3, the race of `index.lock`; docs/decisions/0064): an operation stopped after the
/// question is over when its `git` is, not when the signal went: a hook that cleans up a second after `SIGTERM` (as
/// `git` on a busy machine removes its `index.lock`) has done it when the queue is free, and has the time to do it.
///
/// The hook has only commands of the shell: it does not end by itself (a `sleep 60 & wait` ends with its `sleep`, which
/// the same signal kills, before the shell runs its trap), and its trap starts no program (a program that starts may
/// wait seconds for its `exec` on this kind of machine). `read -t 1` from a pipe nobody writes to is its second.
#[test]
fn git4_rel1_a_stopped_operation_is_over_when_its_git_is() {
    let fixture = Fixture::new();
    let root = fixture.repository("over");
    fixture.git(&root, &["branch", "topic"]);
    let started = fixture.path("hook-started");
    let cleaned = fixture.path("hook-cleaned");
    let pipe = fixture.path("hook-pipe");
    let made = std::process::Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .unwrap();
    assert!(made.success(), "mkfifo");
    fixture.hook(
        &root,
        "post-checkout",
        &format!(
            "trap 'read -t 1 second <> \"{pipe}\"; : > \"{cleaned}\"; exit 1' TERM\n: > \"{started}\"\nwhile :; do read -t 1 second <> \"{pipe}\"; done",
            pipe = pipe.display(),
            cleaned = cleaned.display(),
            started = started.display()
        ),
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
    let cancel = running
        .host
        .calls
        .run_command("git.cancel", Vec::new())
        .unwrap();
    wait(cancel).unwrap();
    let stop = running
        .host
        .calls
        .run_confirmed("git.confirm-stop", vec![Argument::new("operation", "1")])
        .unwrap();
    wait(stop).unwrap();
    running.operated();
    assert!(
        cleaned.exists(),
        "the queue was free while the stopped git still cleaned up: the next operation would meet its lock"
    );
    assert!(
        running
            .told()
            .iter()
            .any(|told| told.starts_with("git.stopped:")),
        "the user is told"
    );
}
