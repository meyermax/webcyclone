//! Commits made anew (G11, G12, docs/decisions/0197), on real repositories: the plan that the commands make, what git does
//! with it, and the way back.

use std::path::{Path, PathBuf};

use webcyclone_builtin_git::{
    history::{
        GO_BACK,
        rewrite::{
            Act, CONFIRM_DROP, DROP, EDIT_MESSAGE, FIXUP, INTERACTIVE, Kind, Rewrite, SQUASH,
            SQUASH_INTO,
        },
    },
    log,
};
use webcyclone_core::api::commands::Argument;

use super::{
    branching::start_in,
    history::{ahead, asked, element, id, three},
    support::{Fixture, Running, Start, write},
};

/// The selected commits, as the core gives them.
fn elements(ids: &[&str]) -> Vec<Argument> {
    let all: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
    vec![
        Argument::new("element", ids[0]),
        Argument::new("elements", all),
    ]
}

/// `main` with "first" to "fifth"; each commit has a file of its own, and the third one a message with a body.
fn five(fixture: &Fixture) -> PathBuf {
    let root = three(fixture);
    fixture.git(
        &root,
        &["commit", "-q", "--amend", "-m", "third", "-m", "The body"],
    );
    fixture.commit(&root, "d.txt", "d\n", "fourth");
    fixture.commit(&root, "e.txt", "e\n", "fifth");
    root
}

fn subjects(fixture: &Fixture, root: &Path) -> Vec<String> {
    let log = fixture.git(root, &["log", "--reverse", "--format=%s"]);
    log.lines().map(str::to_owned).collect()
}

/// Runs a command that shows a plan; the plan.
fn plan(running: &Running, command: &str, arguments: Vec<Argument>) -> Rewrite {
    let state = log::source(&running.git).state().clone();
    let seen = state.seen();
    running.command(command, arguments).unwrap();
    assert_eq!(asked(running), ["show git.log with focus"]);
    state.news(seen).rewrite.expect("a plan")
}

/// Starts a plan, as its button does; what the person is told.
fn start(running: &Running, plan: Rewrite) -> String {
    log::source(&running.git).rewrite(plan);
    running.operated();
    running.the_told()
}

/// G11, GT-103: the message of a commit that is not the last one is written anew: the files, the author and the other
/// messages stay, a change that is not committed too; Undo takes the branch back.
#[test]
fn g11_gt103_the_message_of_an_earlier_commit() {
    let fixture = Fixture::new();
    let root = five(&fixture);
    let before = id(&fixture, &root, "HEAD");
    let tree = id(&fixture, &root, "HEAD^{tree}");
    write(&root.join("a.txt"), "not committed\n");
    let running = start_in(&fixture, &root, Start::default());
    let third = id(&fixture, &root, "HEAD~2");
    let mut planned = plan(&running, EDIT_MESSAGE, element(&third));
    assert_eq!((planned.kind, planned.pushed), (Kind::Message, 0));
    assert_eq!(planned.message(0).as_deref(), Some("third\n\nThe body"));
    let message = "Третий: \"$HOME\" `x` 'y'\n\n# not a comment\n%s";
    planned.write(0, message);
    let told = "git.message-edited: The commits of main have the new message";
    assert_eq!(start(&running, planned), told);
    let subject = "Третий: \"$HOME\" `x` 'y'";
    let expected = ["first", "second", subject, "fourth", "fifth"];
    assert_eq!(subjects(&fixture, &root), expected);
    let of_the_third = fixture.git(&root, &["log", "-1", "--format=%B", "HEAD~2"]);
    assert_eq!(of_the_third, message);
    assert_eq!(id(&fixture, &root, "HEAD^{tree}"), tree);
    assert_eq!(fixture.git(&root, &["status", "--porcelain"]), "M a.txt");
    assert_eq!(fixture.git(&root, &["stash", "list"]), "");

    running.command(GO_BACK, Vec::new()).unwrap();
    assert_eq!(id(&fixture, &root, "HEAD"), before);
    assert_eq!(fixture.git(&root, &["status", "--porcelain"]), "M a.txt");
}

/// G11, GT-103: the message of the last commit changes alone: what is staged stays staged.
#[test]
fn g11_gt103_the_message_of_the_last_commit() {
    let fixture = Fixture::new();
    let root = five(&fixture);
    write(&root.join("new.txt"), "staged\n");
    fixture.git(&root, &["add", "new.txt"]);
    let running = start_in(&fixture, &root, Start::default());
    let mut planned = plan(&running, EDIT_MESSAGE, element("HEAD"));
    planned.write(0, "The fifth");
    start(&running, planned);
    assert_eq!(subjects(&fixture, &root)[3..], ["fourth", "The fifth"]);
    assert_eq!(fixture.git(&root, &["status", "--porcelain"]), "A  new.txt");
    // The first commit of the project has no parent; the same message is no change.
    let first = id(&fixture, &root, "HEAD~4");
    let mut planned = plan(&running, EDIT_MESSAGE, element(&first));
    assert_eq!(planned.base, None);
    let told = "git.nothing-to-rewrite: The commits stay as they are";
    assert_eq!(start(&running, planned.clone()), told);
    planned.write(0, "The first");
    start(&running, planned);
    assert_eq!(subjects(&fixture, &root)[..2], ["The first", "second"]);
}

/// G11, GT-104: several commits, not next to one another, become one with the messages of all of them, at the place of the
/// oldest; one commit alone is not squashed.
#[test]
fn g11_gt104_several_commits_become_one() {
    let fixture = Fixture::new();
    let root = five(&fixture);
    let running = start_in(&fixture, &root, Start::default());
    let (fourth, second) = (id(&fixture, &root, "HEAD~1"), id(&fixture, &root, "HEAD~3"));
    let tree = id(&fixture, &root, "HEAD^{tree}");
    let planned = plan(&running, SQUASH, elements(&[&fourth, &second]));
    assert_eq!(planned.message(0).as_deref(), Some("second\n\nfourth"));
    start(&running, planned);
    assert_eq!(
        subjects(&fixture, &root),
        ["first", "second", "third", "fifth"]
    );
    let of_both = fixture.git(&root, &["show", "--format=%B", "--name-only", "HEAD~2"]);
    assert_eq!(of_both, "second\n\nfourth\n\n\nb.txt\nd.txt");
    assert_eq!(id(&fixture, &root, "HEAD^{tree}"), tree);
    running.command(SQUASH, element(&fourth)).unwrap();
    let told = "git.squash-several: Select several commits to make one of them";
    assert_eq!(running.the_told(), told);
}

/// G11, GT-106: commits are dropped after a question that names them and says what a server has; their files go with them.
#[test]
fn g11_gt106_commits_are_dropped_after_a_question() {
    let fixture = Fixture::new();
    let root = five(&fixture);
    let running = start_in(&fixture, &root, Start::default());
    let before = id(&fixture, &root, "HEAD");
    let (fourth, second) = (id(&fixture, &root, "HEAD~1"), id(&fixture, &root, "HEAD~3"));
    running
        .command(DROP, elements(&[&fourth, &second]))
        .unwrap();
    let commits = format!("{fourth} {second}");
    let question = format!(
        "confirm git.confirm-drop current=main count=2 commits=second, fourth pushed=0 -> git.drop-confirmed commits={commits}"
    );
    assert_eq!(asked(&running), [question]);
    assert_eq!(id(&fixture, &root, "HEAD"), before, "not before the answer");
    let answer = vec![Argument::new("commits", commits)];
    running.confirmed(CONFIRM_DROP, answer).unwrap();
    assert_eq!(
        running.the_told(),
        "git.commits-dropped: Dropped from main. Commits: 2"
    );
    assert_eq!(subjects(&fixture, &root), ["first", "third", "fifth"]);
    assert!(!root.join("b.txt").exists() && !root.join("d.txt").exists());
    running.command(GO_BACK, Vec::new()).unwrap();
    assert_eq!(id(&fixture, &root, "HEAD"), before);
    assert!(root.join("d.txt").exists());
}

/// G11: what a server has is counted; a merge among the commits and a commit of another branch are refused.
#[test]
fn g11_what_is_told_and_refused() {
    let fixture = Fixture::new();
    let (_, root) = ahead(&fixture);
    let running = start_in(&fixture, &root, Start::default());
    assert_eq!(plan(&running, EDIT_MESSAGE, element("HEAD~1")).pushed, 0);
    let first = plan(&running, EDIT_MESSAGE, element("HEAD~2"));
    assert_eq!((first.pushed, first.entries.len()), (1, 3));

    fixture.git(&root, &["switch", "-q", "-c", "topic", "HEAD~1"]);
    fixture.commit(&root, "t.txt", "t\n", "of topic");
    let of_topic = id(&fixture, &root, "HEAD");
    fixture.git(&root, &["switch", "-q", "main"]);
    running.settled();
    running.command(EDIT_MESSAGE, element(&of_topic)).unwrap();
    assert!(running.the_told().starts_with("git.not-on-the-branch: "));
    fixture.git(
        &root,
        &["merge", "-q", "--no-ff", "-m", "the merge", "topic"],
    );
    let merge = id(&fixture, &root, "HEAD");
    running.settled();
    running.command(DROP, element("HEAD~1")).unwrap();
    let told = format!(
        "git.rewrite-a-merge: The merge {} is among the commits: they are not made anew",
        &merge[..8]
    );
    assert_eq!(running.the_told(), told);
    assert!(asked(&running).is_empty());
}

/// G11, REL-1: a hook that refuses the message leaves the branch, the files and what is not committed as they were, and no
/// rebase waits.
#[test]
fn g11_a_refused_message_changes_nothing() {
    let fixture = Fixture::new();
    let root = five(&fixture);
    let before = id(&fixture, &root, "HEAD");
    write(&root.join("a.txt"), "not committed\n");
    fixture.hook(
        &root,
        "commit-msg",
        "echo 'the message needs a number' >&2; exit 1",
    );
    let running = start_in(&fixture, &root, Start::default());
    let mut planned = plan(&running, EDIT_MESSAGE, element("HEAD~2"));
    planned.write(0, "refused");
    let told = start(&running, planned);
    assert!(told.contains("the message needs a number"), "{told}");
    assert_eq!(id(&fixture, &root, "HEAD"), before);
    assert_eq!(fixture.git(&root, &["status", "--porcelain"]), "M a.txt");
    assert!(!root.join(".git/rebase-merge").exists());
}

/// G11, REL-1: while a rebase of the person waits nothing is made anew, by a plan from before it neither, and the rebase is
/// not aborted: what the person did in it stays.
#[test]
fn g11_rel1_a_rebase_that_waits_is_left_alone() {
    let fixture = Fixture::new();
    let root = five(&fixture);
    let running = start_in(&fixture, &root, Start::default());
    let mut planned = plan(&running, INTERACTIVE, element("HEAD~1"));
    assert!(planned.choose(1, Act::Drop));
    // It stops after the last commit, which is the head of the plan still.
    let editor = "sequence.editor=sed -i.bak 's/^pick/edit/'";
    let rebase = ["-c", editor, "rebase", "-q", "--interactive", "HEAD~1"];
    fixture.git(&root, &rebase);
    write(&root.join("a.txt"), "done in the rebase\n");
    running.settled();
    let told = "git.rewrite-while-waiting: Not while a merge, a rebase, a cherry-pick or a revert waits: finish it or abort \
                it first";
    assert_eq!(start(&running, planned), told);
    for command in [DROP, EDIT_MESSAGE] {
        running.command(command, element("HEAD")).unwrap();
        assert_eq!(running.the_told(), told, "{command}");
        assert!(asked(&running).is_empty(), "{command}");
    }
    assert!(root.join(".git/rebase-merge").exists());
    let changed = std::fs::read_to_string(root.join("a.txt")).unwrap();
    assert_eq!(changed, "done in the rebase\n");
    assert_eq!(subjects(&fixture, &root).len(), 5);
}

/// G11, GT-105: Fixup… and Squash Into… give the window Commit a message that names the commit; the plan of a rebase puts
/// such commits after the ones they name.
#[test]
fn g11_gt105_the_changes_go_into_a_commit() {
    let fixture = Fixture::new();
    let root = five(&fixture);
    let running = start_in(&fixture, &root, Start::default());
    let message = || running.git.commit().lock().message.clone();
    running.command(FIXUP, element("HEAD~3")).unwrap();
    assert_eq!(message(), "fixup! second");
    assert_eq!(asked(&running), ["show git.commit-window with focus"]);
    running.command(SQUASH_INTO, element("HEAD~3")).unwrap();
    assert_eq!(message(), "squash! second");
    assert_eq!(asked(&running), ["show git.commit-window with focus"]);

    fixture.commit(&root, "b.txt", "mended\n", "fixup! second");
    running.settled();
    let planned = plan(&running, INTERACTIVE, element("HEAD~4"));
    let acts: Vec<String> = planned
        .entries
        .iter()
        .map(|entry| format!("{:?} {}", entry.act, entry.subject))
        .collect();
    let expected = [
        "Pick second",
        "Fixup fixup! second",
        "Pick third",
        "Pick fourth",
        "Pick fifth",
    ];
    assert_eq!(acts, expected);
    start(&running, planned);
    let expected = ["first", "second", "third", "fourth", "fifth"];
    assert_eq!(subjects(&fixture, &root), expected);
    let mended = fixture.git(&root, &["show", "HEAD~3:b.txt"]);
    assert_eq!(mended, "mended");
}

/// G12, GT-107: a plan with another order, a message, a commit that is dropped and one where the rebase stops: it waits
/// there, and goes on with Continue, the message of a later commit too.
#[test]
fn g12_gt107_the_rebase_stops_and_goes_on() {
    let fixture = Fixture::new();
    let root = five(&fixture);
    let running = start_in(&fixture, &root, Start::default());
    let mut planned = plan(&running, INTERACTIVE, element("HEAD~3"));
    assert_eq!(planned.kind, Kind::List);
    // third, second (stops), fourth (dropped), fifth with a message.
    assert_eq!(planned.move_by(0, true), Some(1));
    assert!(planned.choose(1, Act::Stop) && planned.choose(2, Act::Drop));
    assert!(planned.choose(3, Act::Reword));
    planned.write(3, "The last one");
    let told = start(&running, planned);
    assert!(told.starts_with("git.rebase-stopped: "), "{told}");
    assert_eq!(subjects(&fixture, &root), ["first", "third", "second"]);
    write(&root.join("b.txt"), "changed at the stop\n");
    fixture.git(&root, &["commit", "-q", "-a", "--amend", "--no-edit"]);
    running.settled();
    running.command("git.continue", Vec::new()).unwrap();
    let expected = ["first", "third", "second", "The last one"];
    assert_eq!(subjects(&fixture, &root), expected);
    assert!(!root.join("d.txt").exists());
    let changed = std::fs::read_to_string(root.join("b.txt")).unwrap();
    assert_eq!(changed, "changed at the stop\n");
}

/// G12: a branch that moved after the plan was made is not touched.
#[test]
fn g12_a_plan_of_another_branch_is_not_done() {
    let fixture = Fixture::new();
    let root = five(&fixture);
    let running = start_in(&fixture, &root, Start::default());
    let mut planned = plan(&running, INTERACTIVE, element("HEAD~1"));
    planned.choose(1, Act::Drop);
    fixture.commit(&root, "f.txt", "f\n", "sixth");
    running.settled();
    let told = start(&running, planned);
    assert!(told.starts_with("git.branch-moved: "), "{told}");
    assert_eq!(subjects(&fixture, &root).len(), 6);
}
