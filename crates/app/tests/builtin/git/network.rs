//! Push, pull and fetch (GIT-5, step 7 of stage 3, docs/decisions/0057) against a bare repository in a temporary
//! directory instead of a server: a new branch and its push with the references of the bare repository
//! compared, the refusals of a push, branches that diverged, a conflict of a pull, no access, no repository, a
//! host that is not there, a password that is never asked, a push that is cancelled with its group, the list
//! and the commands that do not wait for `git` (AR-4), and thousands of branches.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use webcyclone_core::{
    Limits,
    api::commands::Argument,
    testing::{eventually, wait},
};

use super::{
    branching::start_in,
    support::{Fixture, Start, executable, write},
};

/// A bare repository `origin.git` with `main` of a seed, and a clone of it, `work`.
pub fn server(fixture: &Fixture) -> (PathBuf, PathBuf) {
    let seed = fixture.repository("seed");
    let origin = fixture.path("origin.git");
    fixture.git(
        &fixture.top,
        &[
            "clone",
            "-q",
            "--bare",
            seed.to_str().unwrap(),
            origin.to_str().unwrap(),
        ],
    );
    let work = clone(fixture, &origin, "work");
    (origin, work)
}

pub fn clone(fixture: &Fixture, origin: &Path, name: &str) -> PathBuf {
    let path = fixture.path(name);
    fixture.git(
        &fixture.top,
        &[
            "clone",
            "-q",
            origin.to_str().unwrap(),
            path.to_str().unwrap(),
        ],
    );
    path
}

/// The id a reference of a repository names, or nothing.
pub fn reference(fixture: &Fixture, repository: &Path, name: &str) -> Option<String> {
    let output = fixture.git_output(repository, &["rev-parse", "--verify", "-q", name]);
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// GIT-5, GIT-4: the scenario of the acceptance without a terminal: a new branch, a commit, a push that makes it
/// a branch of the server with this one as its upstream; the references of the bare repository are compared; a
/// second push says how many commits it pushed, a third one that there was nothing.
#[test]
fn git5_a_new_branch_and_its_push_with_the_upstream() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let running = start_in(&fixture, &work, Start::default());
    running
        .command("git.create-branch", vec![Argument::new("text", "feature")])
        .unwrap();
    fixture.commit(&work, "f.txt", "f\n", "feature");
    running.command("git.push-now", Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.pushed-new: Pushed feature to the new branch origin/feature, which is its upstream from now on"
    );
    let local = reference(&fixture, &work, "refs/heads/feature").unwrap();
    assert_eq!(
        reference(&fixture, &origin, "refs/heads/feature"),
        Some(local)
    );
    assert_eq!(
        fixture.git(&work, &["config", "branch.feature.remote"]),
        "origin"
    );
    assert_eq!(
        fixture.git(&work, &["config", "branch.feature.merge"]),
        "refs/heads/feature"
    );
    assert_eq!(running.branch_item().as_deref(), Some("feature"));

    fixture.commit(&work, "f.txt", "f2\n", "two");
    fixture.commit(&work, "f.txt", "f3\n", "three");
    running.settled();
    assert_eq!(running.branch_item().as_deref(), Some("feature ↑2"));
    running.command("git.push-now", Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.pushed: Pushed feature to origin/feature. Commits pushed: 2"
    );
    assert_eq!(
        reference(&fixture, &origin, "refs/heads/feature"),
        reference(&fixture, &work, "HEAD")
    );
    assert_eq!(running.branch_item().as_deref(), Some("feature"));
    running.command("git.push-now", Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.push-up-to-date: Nothing to push: origin/feature has every commit of feature"
    );
}

/// GIT-5: a push that the server refuses: it has commits this one does not (fetch first), and after a fetch the
/// branch is behind (non-fast-forward); a hook of the server that refuses with its words. The server keeps its
/// branch.
#[test]
fn git5_the_refusals_of_a_push() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let other = clone(&fixture, &origin, "other");
    fixture.commit(&other, "o.txt", "o\n", "other first");
    fixture.git(&other, &["push", "-q", "origin", "main"]);
    let theirs = reference(&fixture, &origin, "refs/heads/main");
    let running = start_in(&fixture, &work, Start::default());
    fixture.commit(&work, "w.txt", "w\n", "mine");
    running.settled();
    running.command("git.push-now", Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.push-rejected: The push is rejected: origin/main has commits that main does not. Rebase or Merge brings \
         them in and pushes again, Force Push replaces them"
    );
    running.command("git.fetch", Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.fetched: Fetched from origin. References updated: 1"
    );
    assert_eq!(running.branch_item().as_deref(), Some("main ↑1 ↓1"));
    running.command("git.push-now", Vec::new()).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.push-rejected: "), "{told}");
    assert_eq!(reference(&fixture, &origin, "refs/heads/main"), theirs);

    // A hook of the server.
    executable(
        &origin.join("hooks/pre-receive"),
        "#!/bin/sh\necho 'The branch main is protected' >&2\nexit 1\n",
    );
    fixture.git(&work, &["reset", "-q", "--hard", "origin/main"]);
    fixture.commit(&work, "w.txt", "w\n", "mine again");
    running.settled();
    running.command("git.push-now", Vec::new()).unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with("git.failed.remote-rejected: The remote repository rejected the push:\n")
            && told.contains("remote: The branch main is protected"),
        "{told}"
    );
}

/// GIT-5: Update Project when both sides moved: without a setting git does not know how to join them, and the
/// user is told what to set; with `pull.rebase false` a conflict of the merge, with `true` of the rebase; without
/// a conflict the project is updated; then it is up to date.
#[test]
fn git5_update_project_with_branches_that_diverged() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let other = clone(&fixture, &origin, "other");
    fixture.commit(&other, "a.txt", "theirs\n", "theirs");
    fixture.git(&other, &["push", "-q", "origin", "main"]);
    let running = start_in(&fixture, &work, Start::default());
    fixture.commit(&work, "a.txt", "mine\n", "mine");
    running.settled();
    running.command("git.pull", Vec::new()).unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with("git.failed.diverged: The branch and its upstream have both changed"),
        "{told}"
    );

    fixture.git(&work, &["config", "pull.rebase", "false"]);
    running.command("git.pull", Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.failed.conflict-merge: The merge stopped with conflicts in a.txt. Resolve them, then Continue Merge or \
         Rebase; Abort Merge or Rebase goes back"
    );
    assert_eq!(running.branch_item().as_deref(), Some("Merging main"));
    fixture.git(&work, &["merge", "--abort"]);

    fixture.git(&work, &["config", "pull.rebase", "true"]);
    running.settled();
    running.command("git.pull", Vec::new()).unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with("git.failed.conflict-rebase: The rebase stopped with conflicts in a.txt"),
        "{told}"
    );
    fixture.git(&work, &["rebase", "--abort"]);

    // Without a conflict.
    fixture.git(&work, &["reset", "-q", "--hard", "HEAD~1"]);
    fixture.commit(&work, "b.txt", "b\n", "mine elsewhere");
    running.settled();
    running.command("git.pull", Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.pulled: The project is updated from origin/main. Commits: 1, files: 1"
    );
    assert_eq!(
        std::fs::read_to_string(work.join("a.txt")).unwrap(),
        "theirs\n"
    );
    running.command("git.pull", Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.pull-up-to-date: The project is up to date with origin/main"
    );

    // A branch without an upstream, not on the remote yet: Push makes one (review C, finding 11).
    fixture.git(&work, &["switch", "-q", "-c", "alone"]);
    running.settled();
    running.command("git.pull", Vec::new()).unwrap();
    assert!(
        running
            .the_told()
            .starts_with("git.not-pushed-yet: The branch alone is not on origin yet")
    );
}

/// GIT-5: what the network says when the remote is not where it should be: a directory that may not be written
/// (no access), one that is not there, a host that does not answer, and a server that wants a password the
/// application never asks for. Nothing waits for an answer of the user.
#[test]
fn git5_no_access_no_repository_no_host_and_no_password() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let running = start_in(&fixture, &work, Start::default());
    fixture.commit(&work, "w.txt", "w\n", "mine");
    running.settled();

    // A directory without the rights to write.
    make_read_only(&origin, true);
    running.command("git.push-now", Vec::new()).unwrap();
    let told = running.the_told();
    make_read_only(&origin, false);
    assert!(
        told.starts_with(
            "git.failed.no-access: No access to the remote repository: the application asks \
                              for no password"
        ),
        "{told}"
    );
    assert!(
        told.contains("unable to create temporary object directory"),
        "{told}"
    );

    let set_url = |url: &str| fixture.git(&work, &["remote", "set-url", "origin", url]);
    set_url(fixture.path("nowhere.git").to_str().unwrap());
    running.command("git.fetch", Vec::new()).unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with("git.failed.repository-not-found: The remote repository is not found"),
        "{told}"
    );

    set_url("ssh://git@127.0.0.1:1/x.git");
    running.command("git.push-now", Vec::new()).unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with("git.failed.unreachable: The remote host cannot be reached"),
        "{told}"
    );

    // An `ssh` that says what a server says to a key it does not know, as `ssh` with no agent does.
    let ssh = fixture.path("ssh-without-key");
    executable(
        &ssh,
        "#!/bin/sh\necho 'git@example.org: Permission denied (publickey).' >&2\nexit 255\n",
    );
    fixture.git(&work, &["config", "core.sshCommand", ssh.to_str().unwrap()]);
    set_url("ssh://git@example.org/x.git");
    let began = Instant::now();
    running.command("git.fetch", Vec::new()).unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with("git.failed.no-access: No access to the remote repository: the application asks for \
                          no password, so let git get in without questions, with your SSH key in the ssh agent")
            && told.contains("Permission denied (publickey)"),
        "{told}"
    );
    // Had git or ssh waited for an answer, the operation would not have ended (`Running::operated`).
    eprintln!("no password: told in {:?}", began.elapsed());
}

fn make_read_only(directory: &Path, read_only: bool) {
    for entry in walk(directory) {
        let mut permissions = std::fs::metadata(&entry).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(
            &mut permissions,
            match (read_only, entry.is_dir()) {
                (true, true) => 0o555,
                (true, false) => 0o444,
                (false, true) => 0o755,
                (false, false) => 0o644,
            },
        );
        std::fs::set_permissions(&entry, permissions).unwrap();
    }
}

fn walk(directory: &Path) -> Vec<PathBuf> {
    let mut found = vec![directory.to_owned()];
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => found.extend(walk(&path)),
            false => found.push(path),
        }
    }
    found
}

/// GIT-5, REL-1: a push whose hook takes long shows that it runs, busy, and is cancelled by pressing its status
/// item: the hook goes with `git`, its group ends, the server has nothing, the user is told.
#[test]
fn git5_a_push_is_cancelled_with_its_group() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let pid = fixture.path("hook.pid");
    fixture.hook(
        &work,
        "pre-push",
        &format!("echo $$ > '{}'\nsleep 60", pid.display()),
    );
    let running = start_in(&fixture, &work, Start::default());
    fixture.commit(&work, "w.txt", "w\n", "mine");
    running.settled();
    let push = running
        .host
        .calls
        .run_command("git.push-now", Vec::new())
        .unwrap();
    wait(push).unwrap();
    eventually(|| pid.exists() && !std::fs::read_to_string(&pid).unwrap().trim().is_empty());
    // A short one would not blink.
    eventually(|| running.status_item("git.operation").is_some());
    let item = running
        .status_item("git.operation")
        .expect("the way to stop it");
    // What runs is said by the indicator of the operations beside it.
    assert_eq!(item.text, "Cancel");
    assert_eq!(
        item.level,
        webcyclone_core::api::status_bar::StatusLevel::Normal
    );
    assert_eq!(item.command.as_deref(), Some("git.cancel"));
    assert_eq!(item.tooltip.as_deref(), Some("Click to cancel"));
    let hook: u32 = std::fs::read_to_string(&pid)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    // As the status item does when it is pressed.
    let cancel = running
        .host
        .calls
        .run_command("git.cancel", Vec::new())
        .unwrap();
    wait(cancel).unwrap();
    running.operated();
    eventually(|| !is_alive(hook));
    assert_eq!(
        running.the_told(),
        "git.cancelled: The Git operation is cancelled"
    );
    assert_eq!(running.status_item("git.operation"), None);
    assert_ne!(
        reference(&fixture, &origin, "refs/heads/main"),
        reference(&fixture, &work, "HEAD")
    );
    // Nothing runs: cancelling says so.
    running.command("git.cancel", Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.nothing-to-cancel: No Git operation runs now"
    );
}

fn is_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .status()
        .is_ok_and(|status| status.success())
}

/// AR-4: while `git` pushes for seconds, the list of branches and the commands of the plugin answer at once: an
/// operation waits at an `await` and holds no thread of the plugin, also when it may have only one.
#[test]
fn ar4_the_list_and_the_commands_answer_while_git_works() {
    let fixture = Fixture::new();
    let (_origin, work) = server(&fixture);
    let pid = fixture.path("hook.pid");
    fixture.hook(
        &work,
        "pre-push",
        &format!("echo $$ > '{}'\nsleep 3", pid.display()),
    );
    let one_thread = Limits {
        threads: 1,
        ..Limits::default()
    };
    let running = start_in(
        &fixture,
        &work,
        Start {
            limits: one_thread,
            ..Start::default()
        },
    );
    fixture.commit(&work, "w.txt", "w\n", "mine");
    running.settled();
    wait(
        running
            .host
            .calls
            .run_command("git.push-now", Vec::new())
            .unwrap(),
    )
    .unwrap();
    eventually(|| pid.exists());
    assert!(running.git.is_operating());
    let began = Instant::now();
    assert_eq!(running.picks(None).len(), 8);
    wait(
        running
            .host
            .calls
            .run_command("git.branches", Vec::new())
            .unwrap(),
    )
    .unwrap();
    let new_branch = vec![Argument::new("text", "while-pushing")];
    wait(
        running
            .host
            .calls
            .run_command("git.create-branch", new_branch)
            .unwrap(),
    )
    .unwrap();
    let took = began.elapsed();
    assert!(running.git.is_operating(), "the push still runs");
    assert!(
        took < Duration::from_secs(2),
        "the list and the commands took {took:?}"
    );
    running.operated();
    let told = running.told();
    assert!(
        told.iter().any(|told| told.starts_with("git.pushed")),
        "{told:?}"
    );
    // The branch was queued behind the push.
    assert_eq!(fixture.head(&work), "while-pushing");
}

/// GIT-4: a repository with three thousand branches: the list has them all, at once.
#[test]
fn git4_thousands_of_branches_do_not_slow_the_list() {
    let fixture = Fixture::new();
    let root = fixture.repository("many");
    let head = fixture.git(&root, &["rev-parse", "HEAD"]);
    let commands: String = (0..3000)
        .map(|number| format!("create refs/heads/topic/{number:04} {head}\ncreate refs/remotes/origin/r{number:04} {head}\n"))
        .collect();
    let input = fixture.path("refs.txt");
    write(&input, &commands);
    let output = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("git update-ref --stdin < '{}'", input.display()))
        .current_dir(&root)
        .envs(fixture.environment())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    fixture.git(&root, &["remote", "add", "origin", "/nowhere"]);
    fixture.git(&root, &["pack-refs", "--all"]);
    let running = start_in(&fixture, &root, Start::default());
    let began = Instant::now();
    let picks = running.picks(None);
    let took = began.elapsed();
    assert_eq!(picks.len(), 6 + 3001 + 3000);
    assert!(took < Duration::from_secs(2), "the items took {took:?}");
    eprintln!("ar4: the items of 6001 branches in {took:?}");
}
