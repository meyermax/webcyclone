//! What changes the history from the log (G9, docs/decisions/0197) on real repositories: Cherry-Pick with its settings,
//! Revert Commit, the ways of Reset with the question before what throws changes away, Undo Commit, and the way back.

use std::path::{Path, PathBuf};

use webcyclone_builtin_git::{
    conflicts::CONTINUE,
    history::{GO_BACK, pick, reset},
};
use webcyclone_core::{
    api::{commands::Argument, texts::Label},
    testing::wait,
};

use super::{
    branching::start_in,
    history::{ahead, asked, element, id, three},
    support::{Fixture, Running, Start, write},
};

/// Several selected commits, as the core gives them: the first one is the element too.
fn elements(ids: &[&str]) -> Vec<Argument> {
    let all: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
    vec![
        Argument::new("element", ids[0]),
        Argument::new("elements", all),
    ]
}

/// The subjects of the last commits, the newest first.
fn subjects(fixture: &Fixture, root: &Path, count: usize) -> Vec<String> {
    let log = fixture.git(root, &["log", &format!("-{count}"), "--format=%s"]);
    log.lines().map(str::to_owned).collect()
}

fn short(id: &str) -> &str {
    &id[..8]
}

/// `main` with "first" and "of main"; `topic` from "first" with "one" (`x.txt`) and "two" (`y.txt`).
fn with_topic(fixture: &Fixture) -> PathBuf {
    let root = fixture.repository("picks");
    fixture.git(&root, &["switch", "-q", "-c", "topic"]);
    fixture.commit(&root, "x.txt", "x\n", "one");
    fixture.commit(&root, "y.txt", "y\n", "two");
    fixture.git(&root, &["switch", "-q", "main"]);
    fixture.commit(&root, "m.txt", "m\n", "of main");
    root
}

/// A merge of `topic` into `main`, which is the last commit.
fn merged(fixture: &Fixture, root: &Path) -> String {
    fixture.git(root, &["merge", "-q", "--no-edit", "topic"]);
    id(fixture, root, "HEAD")
}

fn read(root: &Path, file: &str) -> String {
    std::fs::read_to_string(root.join(file)).unwrap()
}

/// G9, GT-92: the selected commits come to the current branch, the oldest first, without the name of a commit that only
/// this repository has; one that is there already and a merge are not picked.
#[test]
fn g9_gt92_commits_are_picked_in_their_order() {
    let fixture = Fixture::new();
    let root = with_topic(&fixture);
    let before = id(&fixture, &root, "main");
    let (one, two) = (id(&fixture, &root, "topic~1"), id(&fixture, &root, "topic"));
    let running = start_in(&fixture, &root, Start::default());
    running
        .command(pick::CHERRY_PICK, elements(&[&two, &one]))
        .unwrap();
    assert_eq!(
        running.the_told(),
        format!(
            "git.cherry-picked: Cherry-picked to main: {}, {}",
            short(&two),
            short(&one)
        )
    );
    assert_eq!(subjects(&fixture, &root, 3), ["two", "one", "of main"]);
    assert_eq!(id(&fixture, &root, "HEAD~2"), before);
    let message = fixture.git(&root, &["log", "-1", "--format=%B"]);
    assert_eq!(message, "two", "no line about a commit nobody else has");

    let here = id(&fixture, &root, "HEAD");
    running
        .command(pick::CHERRY_PICK, element(&before))
        .unwrap();
    assert_eq!(
        running.the_told(),
        format!(
            "git.cherry-pick-already: main has the commit {} already",
            short(&before)
        )
    );
    fixture.git(&root, &["switch", "-q", "-c", "side", "main~2"]);
    let merge = merged(&fixture, &root);
    fixture.git(&root, &["switch", "-q", "main"]);
    running.settled();
    running.command(pick::CHERRY_PICK, element(&merge)).unwrap();
    assert_eq!(
        running.the_told(),
        format!(
            "git.pick-of-a-merge: {} is a merge: choose the commits that it brought instead",
            short(&merge)
        )
    );
    assert_eq!(id(&fixture, &root, "HEAD"), here);
}

/// G9, GT-92: a commit that is on a server is named in the message, unless the setting says no.
#[test]
fn g9_gt92_the_line_cherry_picked_from() {
    let fixture = Fixture::new();
    let (_, work) = ahead(&fixture);
    fixture.git(&work, &["push", "-q"]);
    fixture.git(&work, &["switch", "-q", "-c", "topic", "main~2"]);
    let second = id(&fixture, &work, "main~1");
    let running = start_in(&fixture, &work, Start::default());
    running
        .command(pick::CHERRY_PICK, element(&second))
        .unwrap();
    assert!(running.the_told().starts_with("git.cherry-picked: "));
    let message = || fixture.git(&work, &["log", "-1", "--format=%B"]);
    assert_eq!(
        message(),
        format!("second\n\n(cherry picked from commit {second})")
    );
    let third = id(&fixture, &work, "main");
    running.host.settings.set(pick::SUFFIX_SETTING, false);
    running.command(pick::CHERRY_PICK, element(&third)).unwrap();
    assert!(running.the_told().starts_with("git.cherry-picked: "));
    assert_eq!(message(), "third");
}

/// G9, GT-92: a commit that changes nothing on the branch is passed over and the others are picked; with the setting it
/// is committed empty.
#[test]
fn g9_gt92_what_becomes_of_an_empty_commit() {
    let fixture = Fixture::new();
    let root = with_topic(&fixture);
    // The same change as "one".
    fixture.commit(&root, "x.txt", "x\n", "the same");
    let before = id(&fixture, &root, "main");
    let (one, two) = (id(&fixture, &root, "topic~1"), id(&fixture, &root, "topic"));
    let running = start_in(&fixture, &root, Start::default());
    running.command(pick::CHERRY_PICK, element(&one)).unwrap();
    assert_eq!(
        running.the_told(),
        format!(
            "git.cherry-pick-nothing: Nothing is picked: main has the changes of {} already",
            short(&one)
        )
    );
    assert_eq!(id(&fixture, &root, "HEAD"), before);
    assert!(!root.join(".git/CHERRY_PICK_HEAD").exists());

    running
        .command(pick::CHERRY_PICK, elements(&[&two, &one]))
        .unwrap();
    assert_eq!(
        running.the_told(),
        format!(
            "git.cherry-picked-partly: Cherry-picked to main: {}, {}. Skipped, because they change nothing there: 1",
            short(&two),
            short(&one)
        )
    );
    assert_eq!(subjects(&fixture, &root, 2), ["two", "the same"]);
    assert!(!root.join(".git/sequencer").exists());

    running.host.settings.set(pick::EMPTY_SETTING, "commit");
    running.command(pick::CHERRY_PICK, element(&one)).unwrap();
    assert!(running.the_told().starts_with("git.cherry-picked: "));
    assert_eq!(subjects(&fixture, &root, 2), ["one", "two"]);
    assert_eq!(
        id(&fixture, &root, "HEAD^{tree}"),
        id(&fixture, &root, "HEAD~1^{tree}")
    );
}

/// G9, GT-92: a cherry-pick that meets a conflict waits, and says that it is one; Continue passes over what was resolved
/// so that nothing is left of it, and goes on with the others.
#[test]
fn g9_gt92_a_conflict_of_a_cherry_pick() {
    let fixture = Fixture::new();
    let root = with_topic(&fixture);
    fixture.commit(&root, "x.txt", "mine\n", "x of main");
    let (one, two) = (id(&fixture, &root, "topic~1"), id(&fixture, &root, "topic"));
    let running = start_in(&fixture, &root, Start::default());
    running
        .command(pick::CHERRY_PICK, elements(&[&two, &one]))
        .unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with(
            "git.failed.conflict-cherry-pick: The cherry-pick stopped with conflicts in x.txt. Resolve them"
        ),
        "{told}"
    );
    write(&root.join("x.txt"), "mine\n");
    running.settled();
    running.command(CONTINUE, Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.continued: "));
    assert_eq!(subjects(&fixture, &root, 2), ["two", "x of main"]);
    assert_eq!(read(&root, "x.txt"), "mine\n");
}

/// G9, GT-93: the commits are reverted, the newest first, each with a commit of its own; what is reverted already is
/// passed over.
#[test]
fn g9_gt93_commits_are_reverted() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let (second, third) = (id(&fixture, &root, "HEAD~1"), id(&fixture, &root, "HEAD"));
    let running = start_in(&fixture, &root, Start::default());
    running.command(pick::REVERT, element(&third)).unwrap();
    assert_eq!(
        running.the_told(),
        format!("git.reverted: Reverted on main: {}", short(&third))
    );
    assert_eq!(subjects(&fixture, &root, 2), ["Revert \"third\"", "third"]);
    assert!(!root.join("c.txt").exists() && root.join("b.txt").exists());

    let once = id(&fixture, &root, "HEAD");
    running.command(pick::REVERT, element(&third)).unwrap();
    assert_eq!(
        running.the_told(),
        format!(
            "git.revert-nothing: Nothing is reverted: nothing of the changes of {} is left on main",
            short(&third)
        )
    );
    assert_eq!(id(&fixture, &root, "HEAD"), once);

    running
        .command(pick::REVERT, elements(&[&third, &second]))
        .unwrap();
    assert_eq!(
        running.the_told(),
        format!(
            "git.reverted-partly: Reverted on main: {}, {}. Skipped, because nothing of them is left there: 1",
            short(&third),
            short(&second)
        )
    );
    assert_eq!(id(&fixture, &root, "HEAD~1"), once);
    assert!(!root.join("b.txt").exists());

    // Both of them on a branch where they are.
    fixture.git(&root, &["switch", "-q", "-c", "again", &third]);
    running.settled();
    running
        .command(pick::REVERT, elements(&[&third, &second]))
        .unwrap();
    assert!(running.the_told().starts_with("git.reverted: "));
    assert_eq!(
        subjects(&fixture, &root, 3),
        ["Revert \"second\"", "Revert \"third\"", "third"]
    );
}

/// G9, GT-93: a commit of another branch and a merge are not reverted; a revert that meets a conflict waits.
#[test]
fn g9_gt93_what_is_not_reverted() {
    let fixture = Fixture::new();
    let root = with_topic(&fixture);
    let one = id(&fixture, &root, "topic~1");
    let running = start_in(&fixture, &root, Start::default());
    running.command(pick::REVERT, element(&one)).unwrap();
    assert_eq!(
        running.the_told(),
        format!(
            "git.revert-elsewhere: main does not have the commit {}, so there is nothing to revert",
            short(&one)
        )
    );
    let merge = merged(&fixture, &root);
    running.settled();
    running.command(pick::REVERT, element(&merge)).unwrap();
    assert!(running.the_told().starts_with("git.pick-of-a-merge: "));
    fixture.commit(&root, "x.txt", "changed\n", "x again");
    running.settled();
    running.command(pick::REVERT, element(&one)).unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with("git.failed.conflict-revert: The revert stopped with conflicts in x.txt"),
        "{told}"
    );
}

fn to(commit: &str, mode: &str) -> Vec<Argument> {
    vec![Argument::new("commit", commit), Argument::new("mode", mode)]
}

fn staged(fixture: &Fixture, root: &Path) -> String {
    fixture.git(root, &["diff", "--cached", "--name-only"])
}

fn untracked(fixture: &Fixture, root: &Path) -> String {
    fixture.git(root, &["ls-files", "--others"])
}

fn undone(running: &Running) -> String {
    running.command(GO_BACK, Vec::new()).unwrap();
    running.the_told()
}

/// G9, GT-94: Reset Current Branch to Here shows the four ways with what each does, and an item runs the command of its
/// way with the commit.
#[test]
fn g9_gt94_the_ways_are_chosen_from_a_list() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let second = id(&fixture, &root, "HEAD~1");
    let running = start_in(&fixture, &root, Start::default());
    running
        .command(reset::RESET_TO_HERE, element(&second))
        .unwrap();
    let list = format!("show-list git.reset-ways {second} center");
    assert_eq!(asked(&running), [list.as_str()]);
    let items = running
        .host
        .calls
        .pick_list_items(reset::WAYS, Some(second.clone()));
    let items = wait(items.unwrap()).unwrap();
    let shown: Vec<(String, String, usize)> = items
        .iter()
        .map(|item| {
            let Label::Message(message) = &item.label else {
                panic!("not a text: {item:?}");
            };
            let label = running.host.registry.message("git", message, "en");
            let name = label.split(':').next().unwrap_or_default().to_owned();
            let command = &item.command;
            assert_eq!(
                command.arguments[0],
                Argument::new("commit", second.as_str())
            );
            (name, command.command.clone(), command.arguments.len())
        })
        .collect();
    let expected = [
        ("Soft", "git.reset-to", 2),
        ("Mixed", "git.reset-to", 2),
        ("Hard", "git.reset-hard", 1),
        ("Keep", "git.reset-to", 2),
    ];
    let expected = expected.map(|(name, command, count)| {
        let (name, command): (String, String) = (name.into(), command.into());
        (name, command, count)
    });
    assert_eq!(shown, expected);
    assert_eq!(items[3].command.arguments[1], Argument::new("mode", "keep"));

    // Reset HEAD: the commit is typed.
    running.command(reset::RESET_HEAD, Vec::new()).unwrap();
    assert_eq!(asked(&running), ["ask-text git.reset-head-to \"HEAD\""]);
    let typed = |text: &str| {
        let text = vec![Argument::new("text", text)];
        running.command(reset::CHOOSE_RESET, text).unwrap();
        asked(&running)
    };
    assert_eq!(
        typed("nothing"),
        ["ask-text git.reset-head-to \"nothing\" error history.reset.unknown"]
    );
    assert_eq!(typed(" HEAD~1 "), [list.as_str()]);
    // A way that is none of them is asked about.
    running
        .command(reset::RESET_TO, to(&second, "merge"))
        .unwrap();
    assert_eq!(asked(&running), [list]);
}

/// G9, GT-94: Soft leaves the files and stages the changes, Mixed leaves the files and stages nothing; Undo takes the
/// branch and the index back; a reset to where the branch is has no way back.
#[test]
fn g9_gt94_soft_and_mixed_leave_the_files() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let (first, third) = (id(&fixture, &root, "HEAD~2"), id(&fixture, &root, "HEAD"));
    let running = start_in(&fixture, &root, Start::default());
    for (mode, in_the_index, unknown) in
        [("soft", "b.txt\nc.txt", ""), ("mixed", "", "b.txt\nc.txt")]
    {
        running.command(reset::RESET_TO, to(&first, mode)).unwrap();
        assert_eq!(
            running.the_told(),
            format!(
                "git.reset-done: main is on {} now ({mode}). Commits that left it: 2",
                short(&first)
            )
        );
        assert_eq!(id(&fixture, &root, "main"), first);
        assert_eq!(staged(&fixture, &root), in_the_index, "{mode}");
        assert_eq!(untracked(&fixture, &root), unknown, "{mode}");
        assert_eq!(
            undone(&running),
            format!(
                "git.went-back: main is on {} again, as before",
                short(&third)
            ),
        );
        assert_eq!(id(&fixture, &root, "main"), third);
        assert_eq!(fixture.git(&root, &["status", "--porcelain"]), "", "{mode}");
    }
    fixture.git(&root, &["rm", "-q", "--cached", "c.txt"]);
    running.settled();
    running
        .command(reset::RESET_TO, to("HEAD", "mixed"))
        .unwrap();
    assert_eq!(
        running.the_told(),
        format!(
            "git.reset-in-place: main stays on {}, its files and its index are reset (mixed)",
            short(&third)
        )
    );
    assert_eq!(staged(&fixture, &root), "");
    assert!(undone(&running).starts_with("git.nothing-to-go-back: "));
    assert!(asked(&running).is_empty(), "nothing is lost, nothing asked");
}

/// G9, GT-94: Keep takes the files to the commit and leaves the changes of the person; when they clash nothing is done,
/// and the file is named.
#[test]
fn g9_gt94_keep_leaves_the_changes_of_the_person() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let (first, third) = (id(&fixture, &root, "HEAD~2"), id(&fixture, &root, "HEAD"));
    let running = start_in(&fixture, &root, Start::default());
    write(&root.join("a.txt"), "mine\n");
    running
        .command(reset::RESET_TO, to(&first, "keep"))
        .unwrap();
    assert!(running.the_told().starts_with("git.reset-done: "));
    assert_eq!(id(&fixture, &root, "main"), first);
    assert_eq!(read(&root, "a.txt"), "mine\n");
    assert!(!root.join("b.txt").exists());
    assert!(undone(&running).starts_with("git.went-back: "));
    assert_eq!(id(&fixture, &root, "main"), third);
    assert_eq!(read(&root, "a.txt"), "mine\n");
    assert!(root.join("b.txt").exists());

    write(&root.join("b.txt"), "mine\n");
    running
        .command(reset::RESET_TO, to(&first, "keep"))
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.failed.local-changes: Your local changes would be overwritten: b.txt. Commit or stash them first"
    );
    assert_eq!(id(&fixture, &root, "main"), third);
    assert_eq!(read(&root, "b.txt"), "mine\n");
}

/// G9, GT-94: Hard asks with the files whose changes nobody has, also the ones that git does not know in the way of the
/// commit, and with the commits that leave; Undo brings the commits back; without anything to lose it does not ask.
#[test]
fn g9_gt94_hard_asks_with_what_is_lost() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let (first, third) = (id(&fixture, &root, "HEAD~2"), id(&fixture, &root, "HEAD"));
    let running = start_in(&fixture, &root, Start::default());
    let question = |commit: &str, files: usize, count: usize| {
        let at = short(commit);
        format!(
            "confirm git.confirm-reset-hard current=main commit={at} files={files} count={count} -> \
             git.reset-hard-confirmed commit={commit}"
        )
    };
    let hard = |commit: &str| vec![Argument::new("commit", commit)];
    write(&root.join("a.txt"), "mine\n");
    running.command(reset::RESET_HARD, hard(&first)).unwrap();
    assert_eq!(asked(&running), [question(&first, 1, 2)]);
    assert_eq!(read(&root, "a.txt"), "mine\n", "not before the answer");
    // An agent that names the way comes to the same question.
    running
        .command(reset::RESET_TO, to(&first, "hard"))
        .unwrap();
    assert_eq!(asked(&running), [question(&first, 1, 2)]);
    running
        .confirmed(reset::CONFIRM_RESET_HARD, hard(&first))
        .unwrap();
    assert_eq!(
        running.the_told(),
        format!(
            "git.reset-done: main is on {} now (hard). Commits that left it: 2",
            short(&first)
        )
    );
    assert_eq!(read(&root, "a.txt"), "one\ntwo\nthree\n");
    assert!(!root.join("b.txt").exists());

    // A file that git does not know, where the commit has one.
    write(&root.join("b.txt"), "mine\n");
    write(&root.join("else.txt"), "mine\n");
    running.command(reset::RESET_HARD, hard(&third)).unwrap();
    assert_eq!(asked(&running), [question(&third, 1, 0)]);
    std::fs::remove_file(root.join("b.txt")).unwrap();
    assert!(undone(&running).starts_with("git.went-back: "));
    assert_eq!(id(&fixture, &root, "main"), third);
    assert_eq!(read(&root, "b.txt"), "b\n");

    fixture.git(&root, &["reset", "-q", "--hard", &first]);
    running.settled();
    running.command(reset::RESET_HARD, hard(&third)).unwrap();
    assert!(asked(&running).is_empty(), "nothing is lost");
    assert!(running.the_told().starts_with("git.reset-done: "));
    assert_eq!(id(&fixture, &root, "main"), third);
    assert_eq!(read(&root, "else.txt"), "mine\n");
    // No file has a change, and commits are lost all the same.
    running.command(reset::RESET_HARD, hard(&first)).unwrap();
    assert_eq!(asked(&running), [question(&first, 0, 2)]);
    assert_eq!(id(&fixture, &root, "main"), third);
}

/// G9, GT-94: HEAD on a commit is reset too, and Undo works only there.
#[test]
fn g9_gt94_head_on_a_commit_is_reset() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let (second, third) = (id(&fixture, &root, "HEAD~1"), id(&fixture, &root, "HEAD"));
    fixture.git(&root, &["switch", "-q", "--detach"]);
    let running = start_in(&fixture, &root, Start::default());
    running
        .command(reset::RESET_TO, to(&second, "keep"))
        .unwrap();
    assert!(running.the_told().starts_with(&format!(
        "git.reset-done: HEAD is on {} now",
        short(&second)
    )));
    // A branch on the same commit is another place.
    fixture.git(&root, &["switch", "-q", "-c", "other"]);
    running.settled();
    assert_eq!(
        undone(&running),
        "git.branch-moved: HEAD has changed since, so nothing is done"
    );
    assert_eq!(id(&fixture, &root, "HEAD"), second);
    fixture.git(&root, &["switch", "-q", "--detach"]);
    running.settled();
    assert_eq!(
        undone(&running),
        format!(
            "git.went-back: HEAD is on {} again, as before",
            short(&third)
        )
    );
    assert_eq!(id(&fixture, &root, "HEAD"), third);
    assert_eq!(id(&fixture, &root, "main"), third);
}

/// G9, GT-95: the last commit is undone: the branch is on the one before, the changes are staged, the message is in the
/// window Commit, which shows itself; Undo makes it the commit again and takes the message away.
#[test]
fn g9_gt95_the_last_commit_is_undone() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let second = id(&fixture, &root, "HEAD");
    write(&root.join("a.txt"), "changed\n");
    fixture.git(&root, &["commit", "-q", "-am", "Subject", "-m", "The body"]);
    let last = id(&fixture, &root, "HEAD");
    let running = start_in(&fixture, &root, Start::default());
    let message = || running.git.commit().lock().message.clone();
    running.command(reset::UNDO_COMMIT, element(&last)).unwrap();
    assert_eq!(
        running.the_told(),
        format!(
            "git.commit-undone: The commit {} is undone: its changes and its message are in the window Commit",
            short(&last)
        )
    );
    let shown = asked(&running);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(shown[0].starts_with("show git.commit-window"), "{shown:?}");
    assert_eq!(id(&fixture, &root, "main"), second);
    assert_eq!(staged(&fixture, &root), "a.txt");
    assert_eq!(message(), "Subject\n\nThe body");
    assert!(undone(&running).starts_with("git.went-back: "));
    assert_eq!(id(&fixture, &root, "main"), last);
    assert_eq!(message(), "");

    // What the person has typed stays, under the message of the commit; the way back does not touch it.
    running.git.commit().set_message("typed".into());
    running.command(reset::UNDO_COMMIT, element(&last)).unwrap();
    running.told();
    assert_eq!(message(), "Subject\n\nThe body\n\ntyped");
    undone(&running);
    assert_eq!(message(), "Subject\n\nThe body\n\ntyped");
}

/// G9, GT-95: only the last commit is undone, and not a merge, one that a server has, or the first one.
#[test]
fn g9_gt95_what_is_not_undone() {
    let fixture = Fixture::new();
    let (_, work) = ahead(&fixture);
    let running = start_in(&fixture, &work, Start::default());
    let undo = |commit: &str| {
        running.settled();
        running
            .command(reset::UNDO_COMMIT, element(commit))
            .unwrap();
        running.the_told()
    };
    let (second, third) = (id(&fixture, &work, "main~1"), id(&fixture, &work, "main"));
    assert_eq!(
        undo(&second),
        format!(
            "git.undo-not-last: {} is not the last commit of main, and only the last one is undone",
            short(&second)
        )
    );
    fixture.git(&work, &["push", "-q"]);
    assert_eq!(
        undo(&third),
        format!(
            "git.undo-pushed: {} is on a server already. Revert Commit takes its changes back with a new commit",
            short(&third)
        )
    );
    fixture.git(&work, &["switch", "-q", "-c", "topic", "main~1"]);
    fixture.commit(&work, "t.txt", "t\n", "of the topic");
    fixture.git(&work, &["merge", "-q", "--no-edit", "main"]);
    let merge = id(&fixture, &work, "HEAD");
    assert!(undo(&merge).starts_with("git.undo-of-a-merge: "));
    assert_eq!(id(&fixture, &work, "HEAD"), merge);

    let new = fixture.repository("new");
    let alone = start_in(&fixture, &new, Start::default());
    let first = id(&fixture, &new, "HEAD");
    alone.command(reset::UNDO_COMMIT, element(&first)).unwrap();
    assert!(alone.the_told().starts_with("git.undo-first: "));
    assert_eq!(id(&fixture, &new, "HEAD"), first);
}
