//! What comes from the servers (G22, G23 and the tags of G33, docs/decisions/0195): the commits an update brought in, the
//! fetch by itself and which tags come, against a bare repository in a temporary directory.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use webcyclone_builtin_git::{
    incoming, log,
    run::{Access, GitRun},
    update,
};
use webcyclone_core::testing::{eventually, wait};

use super::{
    branching::start_in,
    log_filters::ids,
    network::{clone, reference, server},
    support::{Fixture, Running, Start, executable},
};

const MINUTE: Duration = Duration::from_secs(60);

/// Two commits of somebody else on the server, with three files.
fn two_of_others(fixture: &Fixture, origin: &Path) -> PathBuf {
    let other = clone(fixture, origin, "other");
    fixture.commit(&other, "one.txt", "1\n", "one");
    std::fs::write(other.join("three.txt"), "3\n").unwrap();
    fixture.git(&other, &["add", "three.txt"]);
    fixture.commit(&other, "two.txt", "2\n", "two");
    fixture.git(&other, &["push", "-q", "origin", "main"]);
    other
}

/// The look of the task at `now`.
fn look(running: &Running, now: SystemTime) -> bool {
    wait(running.git.fetch_when_it_is_time(now))
}

/// G22, GT-87, GT-157: the notification of an update says how much came, and its button shows these commits in the log: the
/// ones of the server, neither an own one that the rebase made anew nor the merge.
#[test]
fn g22_gt87_what_an_update_brought_in() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let running = start_in(&fixture, &work, Start::default());
    running.command(incoming::SHOW, Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.nothing-updated: Nothing came with an update since the project is open"
    );
    let source = log::source(&running.git);
    assert_eq!(source.state().filter().branch, None);

    two_of_others(&fixture, &origin);
    fixture.commit(&work, "mine.txt", "mine\n", "mine");
    running.settled();
    let mine = fixture.git(&work, &["rev-parse", "HEAD"]);
    for method in ["rebase", "merge"] {
        fixture.git(&work, &["reset", "-q", "--hard", &mine]);
        running.settled();
        running.host.settings.set(update::METHOD, method);
        source.state().set_branch(None);
        running.command("git.pull", Vec::new()).unwrap();
        let shown = running.store.shown("en");
        let actions = shown[0].actions.iter();
        let actions: Vec<&str> = actions.map(|action| action.title.as_str()).collect();
        assert_eq!(actions, ["View Commits"], "{method}");
        assert_eq!(
            running.the_told(),
            "git.pulled: The project is updated from origin/main. Commits: 2, files: 3",
            "{method}"
        );
        running.host.take_log();
        running.command(incoming::SHOW, Vec::new()).unwrap();
        let log = running.host.take_log();
        assert!(log.iter().any(|line| line.contains("git.log")), "{log:?}");
        let theirs = fixture.git(&work, &["log", "-2", "--format=%H", "origin/main"]);
        assert_eq!(ids(&source), theirs.lines().collect::<Vec<_>>(), "{method}");
    }

    // Nothing came: neither told nor remembered.
    running.command("git.pull", Vec::new()).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.pull-up-to-date:"), "{told}");
}

/// G23, GT-159: the arrow of the branch comes without a Fetch, nothing is told and no file changes; the servers are asked
/// once in so many minutes, also counted from the Fetch of a person; never with the setting off nor in a project that is
/// not trusted.
#[test]
fn g23_gt159_the_servers_are_asked_by_themselves() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let running = start_in(&fixture, &work, Start::default());
    let other = two_of_others(&fixture, &origin);
    let now = SystemTime::now();

    running.host.settings.set(incoming::EVERY, 0_i64);
    assert!(!look(&running, now), "off");
    let tooltip = running.status_item("git.branch").unwrap().tooltip.unwrap();
    assert!(!tooltip.contains("Last fetch"), "{tooltip}");
    running.host.settings.set(incoming::EVERY, 10_i64);
    assert!(look(&running, now));
    running.settled();
    assert_eq!(running.branch_item().as_deref(), Some("main ↓2"));
    // G36, GT-01: the tooltip says how old the arrows are.
    let tooltip = running.status_item("git.branch").unwrap().tooltip.unwrap();
    assert!(tooltip.contains(". Last fetch: 20"), "{tooltip}");
    assert!(running.told().is_empty());
    assert!(!work.join("one.txt").exists());

    fixture.commit(&other, "four.txt", "4\n", "four");
    fixture.git(&other, &["push", "-q", "origin", "main"]);
    assert!(!look(&running, now + 9 * MINUTE), "not yet");
    assert!(look(&running, now + 10 * MINUTE));
    running.settled();
    assert_eq!(running.branch_item().as_deref(), Some("main ↓3"));

    // A person asked: the time goes from then.
    running.command("git.fetch", Vec::new()).unwrap();
    running.told();
    let asked = SystemTime::now();
    assert!(!look(&running, asked + 9 * MINUTE));
    running.trust.set(false);
    assert!(!look(&running, asked + 30 * MINUTE), "not trusted");
}

/// G23: a commit does not wait for a server that does not answer: the fetch is ended, and the next look asks again.
#[test]
fn g23_a_commit_does_not_wait_for_the_fetch() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    two_of_others(&fixture, &origin);
    let (slow, started) = (fixture.path("slow.sh"), fixture.path("started"));
    let script = format!(
        "#!/bin/sh\necho asked >> '{}'\nexec sleep 60\n",
        started.display()
    );
    executable(&slow, &script);
    let running = start_in(&fixture, &work, Start::default());
    let key = "remote.origin.uploadpack";
    fixture.git(&work, &["config", key, slow.to_str().unwrap()]);
    let now = SystemTime::now();
    let git = running.git.clone();
    let looking = std::thread::spawn(move || wait(git.fetch_when_it_is_time(now)));
    eventually(|| started.exists());
    let began = Instant::now();
    let commit = ["commit", "-q", "--allow-empty", "-m", "meanwhile"];
    running
        .run(&fixture, GitRun::new(Access::Write, commit))
        .unwrap();
    assert!(!looking.join().unwrap(), "it gave way");
    assert!(began.elapsed() < Duration::from_secs(20));
    let subject = fixture.git(&work, &["log", "-1", "--format=%s"]);
    assert_eq!(subject, "meanwhile");

    fixture.git(&work, &["config", "--unset", key]);
    assert!(look(&running, now + MINUTE), "again at the next look");
    assert_eq!(
        reference(&fixture, &work, "refs/remotes/origin/main"),
        reference(&fixture, &origin, "refs/heads/main")
    );
}

/// G23: a server that gave no access is not asked by itself again, as an agent of the keys may ask the person each time;
/// after a Fetch of the person that went well it is. A server that did not answer is asked again.
#[test]
fn g23_no_access_leaves_the_server_in_peace() {
    let fixture = Fixture::new();
    let (_, work) = server(&fixture);
    let (refuses, asked) = (fixture.path("refuses.sh"), fixture.path("asked"));
    let says = |words: &str| {
        let script = format!(
            "#!/bin/sh\necho asked >> '{}'\necho '{words}' >&2\nexit 128\n",
            asked.display()
        );
        executable(&refuses, &script);
    };
    let times = || std::fs::read_to_string(&asked).map_or(0, |asked| asked.lines().count());
    let running = start_in(&fixture, &work, Start::default());
    let key = "remote.origin.uploadpack";
    fixture.git(&work, &["config", key, refuses.to_str().unwrap()]);
    let now = SystemTime::now();
    says("ssh: connect to host example.org port 22: Connection refused");
    assert!(look(&running, now));
    assert!(look(&running, now + 20 * MINUTE));
    assert_eq!(times(), 2, "no network: again after the same time");

    says("git@example.org: Permission denied (publickey).");
    assert!(look(&running, now + 40 * MINUTE));
    assert!(!look(&running, now + 60 * MINUTE));
    assert_eq!(times(), 3);
    assert!(running.told().is_empty(), "silent");

    fixture.git(&work, &["config", "--unset", key]);
    assert!(!look(&running, now + 80 * MINUTE));
    running.command("git.fetch", Vec::new()).unwrap();
    running.told();
    assert!(look(&running, SystemTime::now() + 20 * MINUTE));
}

/// G33, GT-163: which tags come with Fetch, Update Project and the fetch by itself.
#[test]
fn g33_gt163_which_tags_come() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let other = two_of_others(&fixture, &origin);
    // `near` is at a commit of the branch, `far` at one that no branch has.
    fixture.git(&other, &["tag", "near"]);
    fixture.git(&other, &["switch", "-q", "--detach"]);
    fixture.commit(&other, "far.txt", "far\n", "far");
    fixture.git(&other, &["tag", "far"]);
    fixture.git(&other, &["push", "-q", "origin", "near", "far"]);
    let running = start_in(&fixture, &work, Start::default());
    let before = fixture.git(&work, &["rev-parse", "HEAD"]);
    let tags = || fixture.git(&work, &["tag"]).replace('\n', " ");
    let again = || {
        for tag in tags().split_whitespace() {
            fixture.git(&work, &["tag", "-d", tag]);
        }
        let tracking = "refs/remotes/origin/main";
        fixture.git(&work, &["update-ref", tracking, &before]);
        fixture.git(&work, &["reset", "-q", "--hard", &before]);
        running.settled();
    };
    for (way, expected) in [("auto", "near"), ("always", "far near"), ("never", "")] {
        running.host.settings.set(incoming::TAGS, way);
        for command in ["git.fetch", "git.pull"] {
            again();
            running.command(command, Vec::new()).unwrap();
            running.told();
            assert_eq!(tags(), expected, "{way}: {command}");
        }
        again();
        assert!(look(&running, SystemTime::now() + 30 * MINUTE));
        assert_eq!(tags(), expected, "{way}: by itself");
    }
}
