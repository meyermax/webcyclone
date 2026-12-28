//! The message of a commit and its hooks (G7, GT-40, GT-41, GT-46, GT-50, docs/decisions/0196) on real repositories.

use std::path::Path;

use webcyclone_builtin_git::{commit::Said, failure::Reason};
use webcyclone_core::{
    api::{commands::Argument, pick_lists::PickItem, texts::Label, values::Value},
    testing::wait,
};

use super::{
    commit::{changes_become, commit, refused, start_on, start_with},
    support::{Fixture, Running, Start, write},
};

const COMMIT: &str = "git.commit";
const HOOKS: &str = "git.toggle-hooks";

fn message(running: &Running) -> String {
    running.git.commit().lock().message.clone()
}

fn subjects(fixture: &Fixture, root: &Path) -> Vec<String> {
    let log = fixture.git(root, &["log", "--format=%s"]);
    log.lines().map(str::to_owned).collect()
}

fn history(running: &Running) -> Vec<PickItem> {
    let items = running.host.calls.pick_list_items("git.messages", None);
    wait(items.unwrap()).unwrap()
}

fn first_lines(items: &[PickItem]) -> Vec<String> {
    let lines = items.iter().map(|item| match &item.label {
        Label::Data(line) => line.clone(),
        Label::Message(message) => panic!("a message is data, not {}", message.key),
    });
    lines.collect()
}

/// GT-50: the flag of the hooks turned off, a commit does not run the hook that refuses it, an amend neither; the flag
/// stays as it is after the commit, and turned on the hook refuses again.
#[test]
fn g7_gt50_a_commit_without_the_hooks() {
    let fixture = Fixture::new();
    let root = fixture.repository("hooks");
    fixture.hook(&root, "pre-commit", "echo 'not today' >&2\nexit 1\n");
    write(&root.join("a.txt"), "changed\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    let failure = refused(commit(&running, "Checked", COMMIT));
    assert_ne!(failure.reason, Reason::EmptyMessage);
    assert!(failure.text.contains("not today"), "{failure:?}");

    running.command(HOOKS, Vec::new()).unwrap();
    let said = commit(&running, "Unchecked", COMMIT);
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    running.command("git.toggle-amend", Vec::new()).unwrap();
    let said = commit(&running, "Unchecked again", COMMIT);
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(subjects(&fixture, &root), ["Unchecked again", "first"]);
    assert!(running.git.commit().lock().without_hooks, "it stays off");

    running.command(HOOKS, Vec::new()).unwrap();
    write(&root.join("a.txt"), "changed again\n");
    running
        .command("git.refresh-commit-window", Vec::new())
        .unwrap();
    changes_become(&running, &["a.txt Modified"]);
    let failure = refused(commit(&running, "Checked", COMMIT));
    assert!(failure.text.contains("not today"), "{failure:?}");
}

/// GT-46: a merge that waits has the message of git in the field, without what git says there to the person; the commit
/// ends the merge with it, and the field is empty then. Neither does the hook run when it is turned off.
#[test]
fn g7_gt46_a_merge_has_the_message_of_git() {
    let fixture = Fixture::new();
    let root = fixture.repository("message");
    fixture.git(&root, &["switch", "-q", "-c", "topic"]);
    write(&root.join("a.txt"), "one\nTOPIC\nthree\n");
    fixture.git(&root, &["commit", "-q", "-am", "topic"]);
    fixture.git(&root, &["switch", "-q", "main"]);
    write(&root.join("a.txt"), "one\nMAIN\nthree\n");
    fixture.git(&root, &["commit", "-q", "-am", "main"]);
    fixture.hook(&root, "commit-msg", "exit 1\n");
    let merging = fixture.git_output(&root, &["merge", "topic"]);
    assert!(!merging.status.success());
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Conflicted"]);
    running.settled();
    assert_eq!(message(&running), "Merge branch 'topic'");

    write(&root.join("a.txt"), "one\nBOTH\nthree\n");
    running.command(HOOKS, Vec::new()).unwrap();
    let of_git = message(&running);
    let said = commit(&running, &of_git, COMMIT);
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(subjects(&fixture, &root)[0], "Merge branch 'topic'");
    running.settled();
    assert_eq!(message(&running), "");
}

/// GT-46: the comments of git begin with the sign that the repository says; a line with `#` is a line of the message then.
#[test]
fn g7_gt46_the_comments_begin_with_the_sign_of_the_repository() {
    the_message_with_a_sign(";", "Picked\n\n#7 is done");
}

/// GT-46: `auto` is no sign: the comments of a message that waits begin with `#`.
#[test]
fn g7_gt46_git_may_choose_the_sign_of_the_comments() {
    the_message_with_a_sign("auto", "Picked\n\nautomatic tests");
}

/// A commit with the message is picked, and the message is in the field as it was.
fn the_message_with_a_sign(sign: &str, picked: &str) {
    let fixture = Fixture::new();
    let root = fixture.repository("sign");
    fixture.git(&root, &["config", "core.commentChar", sign]);
    fixture.git(&root, &["switch", "-q", "-c", "topic"]);
    write(&root.join("a.txt"), "one\nTOPIC\nthree\n");
    fixture.git(&root, &["commit", "-q", "-am", picked]);
    fixture.git(&root, &["switch", "-q", "main"]);
    write(&root.join("a.txt"), "one\nMAIN\nthree\n");
    fixture.git(&root, &["commit", "-q", "-am", "main"]);
    let picking = fixture.git_output(&root, &["cherry-pick", "topic"]);
    assert!(!picking.status.success());
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Conflicted"]);
    running.settled();
    assert_eq!(message(&running), picked);
}

/// GT-46: a merge that is aborted takes its message with it.
#[test]
fn g7_gt46_an_aborted_cherry_pick_takes_its_message() {
    let fixture = Fixture::new();
    let root = fixture.repository("aborted");
    fixture.git(&root, &["switch", "-q", "-c", "topic"]);
    write(&root.join("a.txt"), "one\nTOPIC\nthree\n");
    fixture.git(&root, &["commit", "-q", "-am", "Picked"]);
    fixture.git(&root, &["switch", "-q", "main"]);
    write(&root.join("a.txt"), "one\nMAIN\nthree\n");
    fixture.git(&root, &["commit", "-q", "-am", "main"]);
    assert!(
        !fixture
            .git_output(&root, &["cherry-pick", "topic"])
            .status
            .success()
    );
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Conflicted"]);
    running.settled();
    assert_eq!(message(&running), "Picked");
    fixture.git(&root, &["cherry-pick", "--abort"]);
    running
        .command("git.refresh-commit-window", Vec::new())
        .unwrap();
    changes_become(&running, &[]);
    running.settled();
    assert_eq!(message(&running), "");
}

/// GT-41: the history has the messages of the commits, the latest first, with the last commit of the branch at its end;
/// one that is chosen goes into the field whole, and what was typed there goes into the history.
#[test]
fn g7_gt41_an_earlier_message_comes_back() {
    let fixture = Fixture::new();
    let root = fixture.repository("history");
    let running = start_on(&fixture, &root);
    running.settled();
    assert_eq!(first_lines(&history(&running)), ["first"], "of the branch");
    for (text, words) in [("1\n", "One"), ("2\n", "Two\n\nIn two\nlines")] {
        write(&root.join("a.txt"), text);
        running
            .command("git.refresh-commit-window", Vec::new())
            .unwrap();
        changes_become(&running, &["a.txt Modified"]);
        let said = commit(&running, words, COMMIT);
        assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
        running.settled();
    }
    let items = history(&running);
    assert_eq!(first_lines(&items), ["Two", "One"]);
    assert_eq!(items[0].detail.as_deref(), Some("In two lines"));

    running.git.commit().set_message("Half a thought".into());
    let chosen = items[0].command.clone();
    assert_eq!(
        chosen.arguments,
        [Argument::new(
            "text",
            Value::Text("Two\n\nIn two\nlines".into())
        )]
    );
    running.host.take_log();
    running.command(&chosen.command, chosen.arguments).unwrap();
    assert_eq!(message(&running), "Two\n\nIn two\nlines");
    assert_eq!(
        first_lines(&history(&running)),
        ["Half a thought", "Two", "One"]
    );
    let shown = "show git.commit-window with focus";
    assert_eq!(running.host.take_log(), [shown]);
    assert!(running.git.commit().take_message_request());
}

/// G39, GT-42, GT-44: on a branch of a task the message begins with its number and the template of git; nothing is
/// committed while the person adds nothing, and the hints of the template are not in the commit. The next message begins
/// so too, and on another branch without the number.
#[test]
fn g39_the_message_begins_with_the_task_and_the_template() {
    let fixture = Fixture::new();
    let root = fixture.repository("task");
    write(&root.join("template"), "\n# Say why\n");
    fixture.git(&root, &["config", "commit.template", "template"]);
    fixture.git(&root, &["add", "template"]);
    fixture.git(&root, &["commit", "-q", "-m", "template"]);
    fixture.git(&root, &["switch", "-q", "-c", "feature/ABC-12-parser"]);
    write(&root.join("a.txt"), "changed\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    running.settled();
    let begins = "ABC-12: \n# Say why";
    assert_eq!(message(&running), begins);
    let failure = refused(commit(&running, begins, COMMIT));
    assert_eq!(failure.reason, Reason::EmptyMessage);

    let typed = "ABC-12: Fix\n# Say why\n\n# 1 is mine";
    let said = commit(&running, typed, COMMIT);
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    let whole = fixture.git(&root, &["log", "-1", "--format=%B"]);
    assert_eq!(whole, "ABC-12: Fix\n\n# 1 is mine");
    assert_eq!(message(&running), begins, "the next one");

    fixture.git(&root, &["switch", "-q", "main"]);
    running
        .command("git.refresh-commit-window", Vec::new())
        .unwrap();
    running.settled();
    assert_eq!(message(&running), "\n# Say why");
}

/// G39, SEC-2: a project that nobody trusts does not say which file of the person stands in the message.
#[test]
fn g39_sec2_an_untrusted_project_has_no_template() {
    let fixture = Fixture::new();
    let root = fixture.repository("untrusted");
    write(&fixture.path("secret"), "of the person\n");
    let secret = fixture.path("secret").to_string_lossy().into_owned();
    fixture.git(&root, &["config", "commit.template", &secret]);
    let running = start_with(
        &fixture,
        &root,
        Start {
            trusted: false,
            ..Start::default()
        },
    );
    running.settled();
    assert_eq!(message(&running), "");
}
