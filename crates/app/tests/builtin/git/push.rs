//! The window Push Commits (G24, docs/decisions/0199), Force Push and a refused push (G25) on real repositories, with a bare one instead of a server: what a
//! push would send, the files of it, a target that the person names, and when Commit and Push shows the window. The
//! window itself is in `crates/builtin/git/src/views/push` and `tests/git_views/push.rs`.

use std::path::{Path, PathBuf};

use webcyclone_builtin_git::{
    branch_actions,
    log::ChangeKind,
    push::{
        self, Destination, Order, Plan, Range,
        commands::{ASK, ASK_FOR_PROTECTED, PROTECTED, TARGETS},
        force::CONFIRM,
        rejected::{FORCE as FORCE_REJECTED, MERGE, REBASE, UPDATE},
    },
};
use webcyclone_core::{
    api::{commands::Argument, texts::Label},
    testing::{take, wait},
};

use super::{
    branching::start_in,
    network::{reference, server},
    support::{Fixture, Running, Start},
};

const PUSH: &str = "git.push";

fn plan(running: &Running, branch: &str, to: Option<(&str, &str)>) -> Plan {
    let to = to.map(|(remote, branch)| Destination {
        remote: remote.into(),
        branch: branch.into(),
    });
    let source = push::source(&running.git);
    wait(source.plan(branch, to)).unwrap()
}

/// The subjects of the commits, the target, and what is known of it.
fn told(plan: &Plan) -> (Vec<&str>, String) {
    let subjects = plan.commits.iter().map(|commit| commit.subject.as_str());
    let goes = plan.goes.as_ref().map_or("nowhere".to_owned(), |goes| {
        let mut told = goes.target.shown.clone();
        for (is, word) in [
            (goes.is_new, "new"),
            (goes.may_be_upstream, "not the upstream"),
            (goes.target.set_upstream, "becomes the upstream"),
            (goes.behind > 0, "refused"),
        ] {
            if is {
                told = format!("{told}, {word}");
            }
        }
        told
    });
    (subjects.collect(), goes)
}

/// Sends what a plan says, as the button Push does.
fn send(running: &Running, plan: Plan) -> String {
    let source = push::source(&running.git);
    source.push(Order {
        up_to: plan.up_to(),
        repository: plan.repository,
        branch: plan.branch,
        target: plan.goes.expect("a remote").target,
    });
    running.operated();
    running.the_told()
}

/// GT-164: the commits that the upstream does not have, the newest first, and the files of all of them and of one; the
/// push sends them, and nothing is left.
#[test]
fn g24_gt164_what_a_push_sends() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let running = start_in(&fixture, &work, Start::default());
    assert_eq!(
        told(&plan(&running, "", None)),
        (vec![], "origin/main".into())
    );
    fixture.commit(&work, "src/one.txt", "1\n", "one");
    fixture.commit(&work, "two.txt", "2\n", "two\n\nMore about it");
    running.settled();
    let sent = plan(&running, "", None);
    assert_eq!(told(&sent), (vec!["two", "one"], "origin/main".into()));
    let (newest, oldest) = (sent.commits[0].id, sent.commits[1].id);
    assert_eq!((sent.tip, sent.oldest), (newest, Some(oldest)));

    let source = push::source(&running.git);
    let files = |oldest, newest| {
        let files = wait(source.files(Range { oldest, newest })).unwrap();
        let files = files.into_iter().map(|file| (file.kind, file.path));
        files.collect::<Vec<_>>()
    };
    let one = (ChangeKind::Added, "src/one.txt".to_owned());
    let two = (ChangeKind::Added, "two.txt".to_owned());
    assert_eq!(files(oldest, newest), [one.clone(), two.clone()]);
    assert_eq!(files(oldest, oldest), [one]);
    assert_eq!(files(newest, newest), [two]);

    let range = Range { oldest, newest };
    let file = wait(source.files(range)).unwrap().remove(1);
    take(&running.host.log);
    source.open_diff(range, &file);
    assert_eq!(
        take(&running.host.log),
        [format!(
            "open-view git.diff {oldest}^ {newest} two.txt with focus"
        )]
    );

    assert_eq!(
        send(&running, sent),
        "git.pushed: Pushed main to origin/main. Commits pushed: 2"
    );
    assert_eq!(
        reference(&fixture, &origin, "refs/heads/main"),
        Some(newest.to_string())
    );
    assert_eq!(
        told(&plan(&running, "", None)),
        (vec![], "origin/main".into())
    );
}

/// GT-164: a new branch sends only what no branch of the remote has; the person names another target, and the push goes
/// there; it becomes the upstream only when the order says so.
#[test]
fn g24_gt164_the_person_names_the_target() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    fixture.git(&work, &["switch", "-q", "-c", "topic"]);
    fixture.commit(&work, "t.txt", "t\n", "topic");
    fixture.git(&work, &["switch", "-q", "main"]);
    let running = start_in(&fixture, &work, Start::default());
    let new = "origin/topic, new, not the upstream, becomes the upstream";
    assert_eq!(
        told(&plan(&running, "topic", None)),
        (vec!["topic"], new.into())
    );
    // `main` is there: its commit is not sent again.
    let to_main = plan(&running, "topic", Some(("origin", "main")));
    let known = "origin/main, not the upstream, becomes the upstream";
    assert_eq!(told(&to_main), (vec!["topic"], known.into()));

    let mut review = plan(&running, "topic", Some(("origin", "review/topic")));
    review.goes.as_mut().unwrap().target.set_upstream = false;
    assert_eq!(
        send(&running, review),
        "git.pushed-created: Pushed topic to the new branch origin/review/topic"
    );
    let there = reference(&fixture, &origin, "refs/heads/review/topic");
    assert_eq!(there, reference(&fixture, &work, "topic"));
    let config = ["config", "branch.topic.merge"];
    let upstream = |work: &Path| fixture.git_output(work, &config).status.success();
    assert!(!upstream(&work), "the person did not ask for it");
    let there = plan(&running, "topic", Some(("origin", "review/topic")));
    assert_eq!(told(&there).0, [""; 0], "it is there");

    let first = plan(&running, "topic", None);
    assert_eq!(
        told(&first),
        (vec![], new.into()),
        "only the branch is made"
    );
    assert!(first.can_push());
    send(&running, first);
    assert!(upstream(&work));
}

/// GT-164: the window says that the server has more, before the push is refused; of a repository without a remote it says
/// that there is nowhere to push.
#[test]
fn g24_gt164_what_the_server_refuses() {
    let fixture = Fixture::new();
    let (_, work) = server(&fixture);
    let other = fixture.path("other");
    let origin = fixture.path("origin.git");
    let (origin, to) = (origin.to_str().unwrap(), other.to_str().unwrap());
    fixture.git(&fixture.top, &["clone", "-q", origin, to]);
    fixture.commit(&other, "theirs.txt", "t\n", "theirs");
    fixture.git(&other, &["push", "-q", "origin", "main"]);
    fixture.commit(&work, "mine.txt", "m\n", "mine");
    fixture.git(&work, &["fetch", "-q"]);
    let running = start_in(&fixture, &work, Start::default());
    let refused = plan(&running, "", None);
    assert_eq!(
        told(&refused),
        (vec!["mine"], "origin/main, refused".into())
    );
    assert_eq!(refused.goes.as_ref().unwrap().behind, 1);

    let alone = fixture.repository("alone");
    let running = start_in(&fixture, &alone, Start::default());
    let nowhere = plan(&running, "", None);
    assert_eq!(told(&nowhere), (vec![], "nowhere".into()));
    assert!(!nowhere.can_push());
}

/// GT-164: Push shows the window of the current branch, the one of the tree of the branches of its own; without a branch
/// there is nothing to show. The list of the targets has every branch of the remotes.
#[test]
fn g24_gt164_push_shows_the_window() {
    let fixture = Fixture::new();
    let (_, work) = server(&fixture);
    fixture.git(&work, &["branch", "topic"]);
    let running = start_in(&fixture, &work, Start::default());
    let shown = |command: &str, branch: Option<&str>| {
        take(&running.host.log);
        let branch = branch.map(|branch| Argument::new("element", branch));
        let ran = running.command(command, branch.into_iter().collect());
        ran.unwrap();
        let mut log = take(&running.host.log);
        log.retain(|line| line.starts_with("open-view"));
        log
    };
    let window = "open-view git.push-window ";
    assert_eq!(shown(PUSH, None), [format!("{window} with focus")]);
    let topic = shown(branch_actions::PUSH, Some("refs/heads/topic"));
    assert_eq!(topic, [format!("{window}topic with focus")]);
    let main = shown(branch_actions::PUSH, Some("refs/heads/main"));
    assert_eq!(main, [format!("{window} with focus")]);
    assert_eq!(running.told(), [""; 0]);

    let items = running.host.calls.pick_list_items(TARGETS, None);
    let items = wait(items.unwrap()).unwrap().into_iter();
    let items: Vec<_> = items.map(|item| item.label).collect();
    assert_eq!(items, [Label::Data("origin/main".into())]);

    fixture.git(&work, &["switch", "-q", "--detach"]);
    running.settled();
    assert_eq!(shown(PUSH, None), [""; 0]);
    assert!(running.the_told().starts_with("git.detached: "));
}

/// GT-168: Commit and Push shows the window first; with its setting off it sends at once, and with the other one it shows
/// the window only when the commits go to a protected branch.
#[test]
fn g24_gt168_commit_and_push_shows_the_window() {
    let fixture = Fixture::new();
    let (_, work) = server(&fixture);
    {
        let running = start_in(&fixture, &work, Start::default());
        let release = vec!["release/*".to_owned()];
        running.host.settings.set(PROTECTED, release);
        let asks = wait(running.git.asks_before_push());
        assert!(asks, "for any branch until the other setting is on");
    }
    let running = start_in(&fixture, &work, Start::default());
    let asks = |settings: &[(&str, bool)]| {
        for (key, on) in settings {
            running.host.settings.set(key, *on);
        }
        wait(running.git.asks_before_push())
    };
    assert!(asks(&[]), "as the reference does");
    assert!(!asks(&[(ASK, false)]));
    assert!(!asks(&[(ASK_FOR_PROTECTED, true)]), "the first one is off");
    assert!(asks(&[(ASK, true)]), "main is protected by itself");
    let release = vec!["release/*".to_owned()];
    running.host.settings.set(PROTECTED, release);
    assert!(!asks(&[]), "main is not in the list");
    fixture.git(&work, &["switch", "-q", "-c", "release/1"]);
    running.settled();
    assert!(asks(&[]));
}

/// Another person pushes a commit to a branch of the server.
fn pushed_by_another(fixture: &Fixture, origin: &Path, branch: &str, subject: &str) -> String {
    let work = fixture.path(&format!("another {subject}"));
    let (origin, to) = (origin.to_str().unwrap(), work.to_str().unwrap());
    fixture.git(&fixture.top, &["clone", "-q", "-b", branch, origin, to]);
    fixture.commit(&work, &format!("{subject}.txt"), "theirs\n", subject);
    fixture.git(&work, &["push", "-q", "origin", branch]);
    fixture.git(&work, &["rev-parse", "HEAD"])
}

/// A clone on `topic`, which is on the server with one commit, and whose last commit was changed since.
fn with_a_changed_commit(fixture: &Fixture) -> (PathBuf, PathBuf) {
    let (origin, work) = server(fixture);
    fixture.git(&work, &["switch", "-q", "-c", "topic"]);
    fixture.commit(&work, "t.txt", "t\n", "topic");
    fixture.git(&work, &["push", "-q", "-u", "origin", "topic"]);
    fixture.git(&work, &["commit", "-q", "--amend", "-m", "topic again"]);
    (origin, work)
}

fn force(running: &Running) {
    let order = Order {
        repository: None,
        branch: "topic".into(),
        target: plan(running, "", None).goes.unwrap().target,
        up_to: None,
    };
    push::source(&running.git).push_by_force(order, "");
    running.operated();
}

/// The question that was asked since the last call: what it names and the answer that its button gives.
fn question(running: &Running) -> Option<(String, Vec<Argument>)> {
    let log = running.host.take_log().into_iter();
    let asked = format!("confirm {CONFIRM} ");
    let mut line = log.filter_map(|line| line.strip_prefix(&asked).map(str::to_owned));
    let line = line.next_back()?;
    let (texts, answer) = line.split_once(" -> git.force-push-confirmed ")?;
    let answer = answer.split(' ').filter_map(|argument| {
        let (name, value) = argument.split_once('=')?;
        Some(Argument::new(name, value))
    });
    Some((texts.to_owned(), answer.collect()))
}

/// GT-165: Force Push fetches first and names what the server loses, also what came after the last fetch; the answer
/// replaces the branch there. A second answer to the same question does nothing.
#[test]
fn g25_gt165_force_push_asks_what_may_go() {
    let fixture = Fixture::new();
    let (origin, work) = with_a_changed_commit(&fixture);
    pushed_by_another(&fixture, &origin, "topic", "theirs");
    let running = start_in(&fixture, &work, Start::default());
    let before = reference(&fixture, &origin, "refs/heads/topic");
    force(&running);
    let (text, answer) = question(&running).expect("a question");
    assert_eq!(
        text,
        "branch=topic target=origin/topic count=2 commits=theirs\ntopic"
    );
    assert_eq!(running.told(), [""; 0]);
    assert_eq!(reference(&fixture, &origin, "refs/heads/topic"), before);

    running.confirmed(CONFIRM, answer.clone()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.force-pushed: Force-pushed topic to origin/topic. Commits replaced there: 2"
    );
    let now = reference(&fixture, &origin, "refs/heads/topic");
    assert_eq!(now, reference(&fixture, &work, "topic"));
    let theirs = pushed_by_another(&fixture, &origin, "topic", "later");
    running.confirmed(CONFIRM, answer).unwrap();
    assert_eq!(running.told(), [""; 0]);
    assert_eq!(
        reference(&fixture, &origin, "refs/heads/topic"),
        Some(theirs)
    );
}

/// GT-165: what came to the server after the question is not replaced, and a branch that changed since is asked about
/// again.
#[test]
fn g25_gt165_nothing_is_replaced_that_was_not_named() {
    let fixture = Fixture::new();
    let (origin, work) = with_a_changed_commit(&fixture);
    let running = start_in(&fixture, &work, Start::default());
    force(&running);
    let (_, answer) = question(&running).expect("a question");
    let theirs = pushed_by_another(&fixture, &origin, "topic", "theirs");
    running.confirmed(CONFIRM, answer).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.force-push-stale: "), "{told}");
    let there = || reference(&fixture, &origin, "refs/heads/topic");
    assert_eq!(there().as_ref(), Some(&theirs));

    force(&running);
    let (first, answer) = question(&running).expect("a question");
    assert!(first.ends_with("commits=theirs\ntopic"), "{first}");
    fixture.commit(&work, "more.txt", "m\n", "more");
    running.settled();
    running.confirmed(CONFIRM, answer.clone()).unwrap();
    assert_eq!(there().as_ref(), Some(&theirs), "the branch has moved");
    let (_, second) = question(&running).expect("another question");
    assert_ne!(second, answer);
    running.confirmed(CONFIRM, second).unwrap();
    assert_eq!(there(), reference(&fixture, &work, "topic"));
}

/// GT-165: where nothing is lost there is no question: it is a push as any other.
#[test]
fn g25_gt165_a_push_that_loses_nothing_is_not_asked_about() {
    let fixture = Fixture::new();
    let (_, work) = with_a_changed_commit(&fixture);
    fixture.git(&work, &["reset", "-q", "--hard", "origin/topic"]);
    fixture.commit(&work, "more.txt", "m\n", "more");
    let running = start_in(&fixture, &work, Start::default());
    force(&running);
    assert_eq!(question(&running), None);
    assert_eq!(
        running.the_told(),
        "git.pushed: Pushed topic to origin/topic. Commits pushed: 1"
    );
}

/// GT-166: a protected branch is not pushed by force, and its commits are not amended; both follow the setting.
#[test]
fn g25_gt166_the_protected_branches() {
    let fixture = Fixture::new();
    let (origin, work) = with_a_changed_commit(&fixture);
    let before = reference(&fixture, &origin, "refs/heads/topic");
    let running = start_in(&fixture, &work, Start::default());
    let goes = plan(&running, "", None).goes.unwrap();
    assert!(!goes.is_protected);
    let protect = |pattern: &str| {
        let patterns = vec![pattern.to_owned()];
        running.host.settings.set(PROTECTED, patterns);
    };
    protect("top*");
    assert!(plan(&running, "", None).goes.unwrap().is_protected);
    force(&running);
    let told = running.the_told();
    assert!(
        told.starts_with("git.force-push-protected: topic is"),
        "{told}"
    );
    assert_eq!(question(&running), None);
    assert_eq!(reference(&fixture, &origin, "refs/heads/topic"), before);

    let amend = || {
        running.command("git.toggle-amend", Vec::new()).unwrap();
        let is_on = running.git.commit().lock().amend;
        running.git.commit().set_amend(false);
        (is_on, running.told())
    };
    assert_eq!(amend(), (true, vec![]), "this commit is not on the server");
    fixture.git(&work, &["reset", "-q", "--hard", "origin/topic"]);
    running.settled();
    let (is_on, told) = amend();
    assert!(!is_on);
    assert!(
        told[0].starts_with(
            "git.amend-protected: The last commit is on origin/topic, a protected branch"
        ),
        "{told:?}"
    );
    // No other way to amend it leads around that (G38).
    let last = fixture.git(&work, &["rev-parse", "HEAD"]);
    for (command, arguments) in [
        ("git.edit-last-message", Vec::new()),
        ("git.amend-this", vec![Argument::new("commit", last)]),
    ] {
        running.command(command, arguments).unwrap();
        assert!(!running.git.commit().lock().amend, "{command}");
        let told = running.the_told();
        assert!(told.starts_with("git.amend-protected: "), "{told}");
    }
    protect("another");
    assert_eq!(amend(), (true, vec![]));
    // The commit before the last one of a protected branch is on it too.
    protect("main");
    fixture.git(&work, &["reset", "-q", "--hard", "origin/main"]);
    pushed_by_another(&fixture, &origin, "main", "theirs");
    fixture.git(&work, &["fetch", "-q"]);
    running.settled();
    assert!(!amend().0);
}

/// GT-167: a refused push of the current branch offers Rebase and Merge, which bring in what the server has and push
/// again; Force Push asks. The setting does the update by itself.
#[test]
fn g25_gt167_the_ways_out_of_a_refused_push() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let running = start_in(&fixture, &work, Start::default());
    running.command(REBASE, Vec::new()).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.nothing-rejected: "), "{told}");
    let there = || reference(&fixture, &origin, "refs/heads/main");
    let subjects = || {
        let log = fixture.git(&work, &["log", "-3", "--format=%s"]);
        log.lines().map(str::to_owned).collect::<Vec<_>>()
    };
    let refused = |subject: &str| {
        pushed_by_another(&fixture, &origin, "main", &format!("their {subject}"));
        fixture.commit(&work, &format!("{subject}.txt"), "mine\n", subject);
        running.settled();
        running.command("git.push-now", Vec::new()).unwrap();
        running.told()
    };
    let told = refused("rebased");
    assert!(told[0].starts_with("git.push-rejected: "), "{told:?}");
    running.command(REBASE, Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.pushed: Pushed main to origin/main. Commits pushed: 1"
    );
    assert_eq!(subjects()[..2], ["rebased", "their rebased"]);
    assert_eq!(there(), reference(&fixture, &work, "HEAD"));

    let told = refused("merged");
    assert!(told[0].starts_with("git.push-rejected: "), "{told:?}");
    running.command(MERGE, Vec::new()).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.pushed: "), "{told}");
    assert_eq!(subjects()[0], "Merge remote-tracking branch 'origin/main'");
    assert_eq!(there(), reference(&fixture, &work, "HEAD"));

    // Once for all: nobody is asked.
    running.host.settings.set(UPDATE, "rebase");
    let told = refused("by itself");
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].starts_with("git.pushed: "), "{told:?}");
    assert_eq!(subjects()[..2], ["by itself", "their by itself"]);
    assert_eq!(there(), reference(&fixture, &work, "HEAD"));

    running.host.settings.set(UPDATE, "merge");
    let told = refused("merged by itself");
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].starts_with("git.pushed: "), "{told:?}");
    assert_eq!(subjects()[0], "Merge remote-tracking branch 'origin/main'");
    assert_eq!(there(), reference(&fixture, &work, "HEAD"));
}

/// GT-167: the update stops at a conflict as Update Project does and sends nothing; the button of a push of a branch
/// that is not the current one any more changes nothing.
#[test]
fn g25_gt167_the_update_does_not_go_on_over_a_conflict() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let theirs = pushed_by_another(&fixture, &origin, "main", "theirs");
    let running = start_in(&fixture, &work, Start::default());
    fixture.commit(&work, "theirs.txt", "mine\n", "mine");
    running.settled();
    running.command("git.push-now", Vec::new()).unwrap();
    running.told();
    fixture.git(&work, &["switch", "-q", "-c", "topic"]);
    running.settled();
    running.command(MERGE, Vec::new()).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.push-another-branch: "), "{told}");
    assert_eq!(fixture.git(&work, &["log", "-1", "--format=%s"]), "mine");

    fixture.git(&work, &["switch", "-q", "main"]);
    running.settled();
    running.command(REBASE, Vec::new()).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.failed.conflict-rebase: "), "{told}");
    assert_eq!(
        reference(&fixture, &origin, "refs/heads/main"),
        Some(theirs)
    );
}

/// GT-167: a push of another branch than the current one that is refused is told as before: there is nothing to rebase
/// here.
#[test]
fn g25_gt167_another_branch_is_only_told_about() {
    let fixture = Fixture::new();
    let (origin, work) = with_a_changed_commit(&fixture);
    fixture.git(&work, &["switch", "-q", "main"]);
    let running = start_in(&fixture, &work, Start::default());
    let told = send(&running, plan(&running, "topic", None));
    assert!(told.starts_with("git.failed.non-fast-forward: "), "{told}");
    // Force Push is for it too.
    running.command(FORCE_REJECTED, Vec::new()).unwrap();
    let (_, answer) = question(&running).expect("a question");
    running.confirmed(CONFIRM, answer).unwrap();
    assert_eq!(
        reference(&fixture, &origin, "refs/heads/topic"),
        reference(&fixture, &work, "topic")
    );
}
