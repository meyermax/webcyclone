//! Deleting a branch here and on a server, and the way back (G3, docs/decisions/0195), on real repositories with a bare one
//! instead of a server.

use webcyclone_builtin_git::clean_up;
use webcyclone_builtin_git::delete::{
    CONFIRM, CONFIRM_ON_SERVER, CONFIRM_WITH_COMMITS, DELETE_FOLLOWERS, DELETE_TRACKED, RESTORE,
    RESTORE_ON_SERVER, VIEW_COMMITS,
};
use webcyclone_core::api::commands::Argument;

use super::{
    branching::start_in,
    network::{reference, server},
    support::{Fixture, Running, Start},
};

impl Running {
    fn delete(&self, branch: &str) {
        let branch = vec![Argument::new("branch", branch)];
        self.command("git.delete-branch", branch).unwrap();
    }

    fn agree(&self, question: &str, branch: &str, seen: &str) {
        let answer = vec![Argument::new("branch", branch), Argument::new("seen", seen)];
        self.confirmed(question, answer).unwrap();
    }

    fn push_the_button(&self, command: &str) {
        self.command(command, Vec::new()).unwrap();
    }
}

fn asked(question: &str, texts: &str, branch: &str, seen: &str) -> [String; 1] {
    [format!(
        "confirm {question} {texts} -> git.delete-branch-confirmed branch={branch} seen={seen}"
    )]
}

/// G3, GT-10: a branch with commits that nothing else has is deleted only when the person says yes to these commits;
/// Restore brings it back. One whose commits another branch has goes without a question, though git says it is not merged.
#[test]
fn g3_an_unmerged_branch_is_deleted_after_a_question_and_comes_back() {
    let fixture = Fixture::new();
    let root = fixture.repository("delete");
    fixture.git(&root, &["switch", "-q", "-c", "topic"]);
    fixture.commit(&root, "t.txt", "1\n", "first of topic");
    let earlier = fixture.git(&root, &["rev-parse", "HEAD"]);
    fixture.commit(&root, "t.txt", "2\n", "second of topic");
    let tip = fixture.git(&root, &["rev-parse", "HEAD"]);
    fixture.git(&root, &["branch", "twin", &earlier]);
    fixture.git(&root, &["switch", "-q", "main"]);
    let running = start_in(&fixture, &root, Start::default());
    let topic = "refs/heads/topic";
    let is_there = |name: &str| reference(&fixture, &root, name);

    running.push_the_button(RESTORE);
    assert_eq!(
        running.the_told(),
        "git.nothing-deleted: There is no deleted branch to bring back"
    );
    running.delete("refs/heads/twin");
    assert_eq!(running.the_told(), "git.deleted: Deleted the branch twin");
    assert!(running.host.take_log().is_empty(), "nothing is lost");
    assert_eq!(is_there("refs/heads/twin"), None);

    running.delete(topic);
    let texts = "branch=topic count=2 commits=second of topic\nfirst of topic";
    let question = asked(CONFIRM, texts, topic, &tip);
    assert_eq!(running.host.take_log(), question);
    assert!(running.told().is_empty());
    // The answer is about another commit: the person is asked again.
    running.agree(CONFIRM, topic, &earlier);
    assert_eq!(running.host.take_log(), question);
    assert_eq!(is_there(topic).as_ref(), Some(&tip));
    running.agree(CONFIRM, topic, &tip);
    assert_eq!(running.the_told(), "git.deleted: Deleted the branch topic");
    assert_eq!(is_there(topic), None);

    running.push_the_button(RESTORE);
    assert_eq!(
        running.the_told(),
        "git.restored-branch: Restored the branch topic"
    );
    assert_eq!(is_there(topic), Some(tip));
    running.push_the_button(RESTORE);
    assert!(running.the_told().starts_with("git.nothing-deleted:"));
}

/// G3, GT-10: a local branch comes back with its upstream; its notification leads to the branch of the server, which is
/// deleted there after a question and comes back too.
#[test]
fn g3_a_branch_and_the_one_it_follows_are_deleted_and_come_back() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    fixture.git(&work, &["switch", "-q", "-c", "topic"]);
    fixture.commit(&work, "t.txt", "1\n", "of topic");
    fixture.git(&work, &["push", "-q", "-u", "origin", "topic"]);
    let tip = fixture.git(&work, &["rev-parse", "HEAD"]);
    fixture.git(&work, &["switch", "-q", "main"]);
    let running = start_in(&fixture, &work, Start::default());
    let (topic, tracked) = ("refs/heads/topic", "refs/remotes/origin/topic");

    running.delete(topic);
    let told = "git.deleted-follower: Deleted the branch topic";
    assert_eq!(running.the_told(), told);
    running.push_the_button(VIEW_COMMITS);
    assert_eq!(running.host.take_log(), ["show git.log with focus"]);
    running.push_the_button(RESTORE);
    assert!(running.the_told().starts_with("git.restored-branch:"));
    assert_eq!(
        fixture.git(&work, &["rev-parse", "--abbrev-ref", "topic@{upstream}"]),
        "origin/topic"
    );

    running.delete(topic);
    assert_eq!(running.the_told(), told);
    running.push_the_button(DELETE_TRACKED);
    let texts = "branch=origin/topic count=1 commits=of topic";
    let question = asked(CONFIRM_WITH_COMMITS, texts, tracked, &tip);
    assert_eq!(running.host.take_log(), question);
    assert_eq!(reference(&fixture, &origin, topic).as_ref(), Some(&tip));
    running.agree(CONFIRM_WITH_COMMITS, tracked, &tip);
    assert_eq!(
        running.the_told(),
        "git.deleted-on-server: Deleted the branch origin/topic on the server"
    );
    assert_eq!(reference(&fixture, &origin, topic), None);

    running.push_the_button(RESTORE_ON_SERVER);
    assert_eq!(
        running.the_told(),
        "git.restored-branch: Restored the branch origin/topic"
    );
    assert_eq!(reference(&fixture, &origin, topic), Some(tip));
}

/// G3, GT-11: a branch of the server is deleted from its own menu; the notification leads to the local branch that
/// followed it, which asks about its commits. A protected branch stays, and so does one that got new commits after the
/// question.
#[test]
fn g3_a_branch_of_the_server_is_deleted_as_the_person_saw_it() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    fixture.git(&work, &["switch", "-q", "-c", "topic"]);
    fixture.commit(&work, "t.txt", "1\n", "of topic");
    fixture.git(&work, &["push", "-q", "-u", "origin", "topic"]);
    let tip = fixture.git(&work, &["rev-parse", "HEAD"]);
    fixture.git(&work, &["switch", "-q", "main"]);
    let running = start_in(&fixture, &work, Start::default());
    let (topic, tracked) = ("refs/heads/topic", "refs/remotes/origin/topic");

    running.delete("refs/remotes/origin/main");
    assert!(
        running
            .the_told()
            .starts_with("git.delete-protected: origin/main is protected")
    );
    assert!(running.host.take_log().is_empty());

    let element = vec![Argument::new("element", tracked)];
    running.command("git.branch-delete", element).unwrap();
    let question = asked(
        CONFIRM_ON_SERVER,
        "branch=origin/topic count=0 commits=",
        tracked,
        &tip,
    );
    assert_eq!(running.host.take_log(), question);

    let other = fixture.path("other");
    let (from, to) = (origin.to_str().unwrap(), other.to_str().unwrap());
    fixture.git(&fixture.top, &["clone", "-q", "-b", "topic", from, to]);
    fixture.commit(&other, "t.txt", "2\n", "of somebody else");
    fixture.git(&other, &["push", "-q", "origin", "topic"]);
    running.agree(CONFIRM_ON_SERVER, tracked, &tip);
    assert!(
        running
            .the_told()
            .starts_with("git.delete-stale: origin/topic is not deleted")
    );
    assert!(reference(&fixture, &origin, topic).is_some());

    fixture.git(&work, &["fetch", "-q"]);
    let theirs = fixture.git(&work, &["rev-parse", tracked]);
    running.settled();
    running.agree(CONFIRM_WITH_COMMITS, tracked, &theirs);
    assert_eq!(
        running.the_told(),
        "git.deleted-followed: Deleted the branch origin/topic on the server"
    );
    assert_eq!(reference(&fixture, &origin, topic), None);
    running.push_the_button(DELETE_FOLLOWERS);
    let texts = "branch=topic count=1 commits=of topic";
    assert_eq!(running.host.take_log(), asked(CONFIRM, texts, topic, &tip));
    assert_eq!(reference(&fixture, &work, topic), Some(tip));
}

/// G32, GT-18: Clean Up Branches… lists the merged branches and the ones gone on the server; all the merged ones go after
/// a question and come back with one Restore. The favorite branch stays.
#[test]
fn g32_gt18_the_merged_branches_are_deleted_at_once() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let running = start_in(&fixture, &work, Start::default());
    running.push_the_button(clean_up::CLEAN_UP);
    assert!(
        running
            .the_told()
            .starts_with("git.nothing-to-clean-up: There is nothing to clean up")
    );

    fixture.git(&work, &["switch", "-q", "-c", "squashed"]);
    fixture.commit(&work, "s.txt", "1\n", "of squashed");
    fixture.git(&work, &["push", "-q", "-u", "origin", "squashed"]);
    fixture.git(&origin, &["branch", "-q", "-D", "squashed"]);
    fixture.git(&work, &["fetch", "-q", "--prune"]);
    fixture.git(&work, &["switch", "-q", "-c", "now", "main"]);
    for name in ["one", "two"] {
        fixture.git(&work, &["branch", "--no-track", name]);
    }
    running.settled();
    running.push_the_button(clean_up::CLEAN_UP);
    assert_eq!(
        running.host.take_log(),
        ["show-list git.branches-to-clean-up - center"]
    );
    assert_eq!(
        running.list(clean_up::BRANCHES, None),
        [
            "!Delete All Merged Branches (2)… -> git.delete-merged-branches",
            "[Merged into the current branch] one -> git.delete-branch",
            "[Merged into the current branch] two -> git.delete-branch",
            "[Gone on the server] squashed -> git.delete-branch",
        ]
    );
    running.push_the_button(clean_up::DELETE_MERGED);
    assert_eq!(
        running.host.take_log(),
        [
            "confirm git.confirm-delete-merged count=2 branches=one\ntwo -> git.delete-merged-confirmed \
             branches=refs/heads/one\nrefs/heads/two"
        ]
    );
    let names = vec![Argument::new("branches", "refs/heads/one\nrefs/heads/two")];
    running.confirmed(clean_up::CONFIRM, names).unwrap();
    assert_eq!(
        running.the_told(),
        "git.deleted-merged: Deleted merged branches: 2"
    );
    let left = || fixture.git(&work, &["branch", "--format=%(refname:short)"]);
    assert_eq!(left(), "main\nnow\nsquashed");
    running.push_the_button(RESTORE);
    assert_eq!(
        running.the_told(),
        "git.restored-branches: Restored branches: 2"
    );
    assert_eq!(left(), "main\nnow\none\nsquashed\ntwo");
}

/// G32, GT-06: a branch is made without a checkout, from another one too.
#[test]
fn g32_gt06_a_branch_without_a_checkout() {
    let fixture = Fixture::new();
    let (_, work) = server(&fixture);
    let running = start_in(&fixture, &work, Start::default());
    let from = vec![Argument::new("from", "refs/remotes/origin/main")];
    running
        .command("git.new-branch-only", from.clone())
        .unwrap();
    assert_eq!(
        running.host.take_log(),
        ["ask-text git.new-branch-name \"main\""]
    );
    let mut args = vec![Argument::new("text", "topic"), Argument::new("stay", "yes")];
    args.extend(from);
    running.command("git.create-branch", args).unwrap();
    assert_eq!(
        running.the_told(),
        "git.created-branch: Made the branch topic, without a checkout"
    );
    assert_eq!(fixture.head(&work), "main");
    let config = fixture.git_output(&work, &["config", "branch.topic.merge"]);
    assert!(
        !config.status.success(),
        "it follows no branch of another name"
    );
}
