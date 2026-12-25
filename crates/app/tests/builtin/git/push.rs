//! The window Push Commits (G24, docs/decisions/0199) on real repositories, with a bare one instead of a server: what a
//! push would send, the files of it, a target that the person names, and when Commit and Push shows the window. The
//! window itself is in `crates/builtin/git/src/views/push` and `tests/git_views/push.rs`.

use std::path::Path;

use webcyclone_builtin_git::{
    branch_actions,
    log::ChangeKind,
    push::{
        self, Destination, Order, Plan, Range,
        commands::{ASK, ASK_FOR_PROTECTED, PROTECTED, TARGETS},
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
