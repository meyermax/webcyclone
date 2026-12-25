//! What is looked at before a commit (G40, GT-52, GT-53, GT-54, docs/decisions/0196) on real repositories: what git would
//! keep, by the plugin, and the steps of the core, whose answers the test gives.

use std::path::Path;

use webcyclone_builtin_git::{
    commit::{
        Said,
        checks::{Finding, Step},
    },
    failure::Reason,
};
use webcyclone_core::{
    api::{commands::Argument, values::Value},
    testing::eventually,
};

use super::{
    commit::{changes_become, commit, refused, start_on, status},
    support::{Fixture, Running, write},
};

const COMMIT: &str = "git.commit";
const ANYWAY: &str = "git.commit-anyway";

/// What the last commit was refused for, `place what`.
fn found(running: &Running) -> Vec<String> {
    let said = running.git.commit().lock().said.clone();
    let failure = refused(said);
    let Reason::Checks { found, .. } = failure.reason else {
        panic!("not the checks: {failure:?}");
    };
    let line = |finding: &Finding| format!("{} {:?}", finding.place(), finding.what);
    found.iter().map(line).collect()
}

fn is_committed(running: &Running) -> bool {
    let said = running.git.commit().lock().said.clone();
    matches!(said, Some(Said::Committed { .. }))
}

fn count(fixture: &Fixture, root: &Path) -> String {
    fixture.git(root, &["rev-list", "--count", "HEAD"])
}

fn include_all(running: &Running) {
    running
        .command("git.include-all-in-commit", Vec::new())
        .unwrap();
}

/// GT-54: line breaks of Windows that git would keep hold the commit back once, for a new file and for one that did not
/// have them; Commit Anyway makes it, and the next commit of the same files says nothing. A file whose attributes say
/// what its line breaks are is let through, and so is everything with the setting off.
#[test]
fn g40_gt54_line_breaks_of_windows() {
    let fixture = Fixture::new();
    let root = fixture.repository("crlf");
    write(&root.join(".gitattributes"), "*.bat text eol=crlf\n");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "attributes"]);
    write(&root.join("a.txt"), "one\r\ntwo\r\nthree\r\n");
    write(&root.join("new/b.txt"), "1\r\n");
    write(&root.join("run.bat"), "1\r\n");
    let running = start_on(&fixture, &root);
    let changes = ["a.txt Modified", "new/b.txt Untracked", "run.bat Untracked"];
    changes_become(&running, &changes);
    include_all(&running);
    refused(commit(&running, "Windows", COMMIT));
    let expected = ["a.txt WindowsLineBreaks", "new/b.txt WindowsLineBreaks"];
    assert_eq!(found(&running), expected);
    assert_eq!(count(&fixture, &root), "2");
    let left = [" M a.txt", "?? new/b.txt", "?? run.bat"];
    assert_eq!(status(&fixture, &root), left, "the index is as it was");

    commit(&running, "Windows", ANYWAY);
    assert!(is_committed(&running));
    assert_eq!(count(&fixture, &root), "3");
    write(&root.join("a.txt"), "one\r\n");
    running.settled();
    changes_become(&running, &["a.txt Modified"]);
    commit(&running, "It has them already", COMMIT);
    assert!(is_committed(&running));

    write(&root.join("c.txt"), "1\r\n");
    running.settled();
    changes_become(&running, &["c.txt Untracked"]);
    include_all(&running);
    running.host.settings.set("git.warn-crlf", false);
    commit(&running, "Off", COMMIT);
    assert!(is_committed(&running));
}

/// GT-54: a large file and a name that Windows does not have, each with its setting; a file that has such a name already
/// is not told of again.
#[test]
fn g40_gt54_large_files_and_names() {
    let fixture = Fixture::new();
    let root = fixture.repository("large");
    write(&root.join("aux.txt"), "1\n");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "a name"]);
    write(&root.join("aux.txt"), "2\n");
    write(&root.join("big.bin"), &"x".repeat(1024 * 1024 + 1));
    write(&root.join("even.bin"), &"x".repeat(1024 * 1024));
    write(&root.join("con/a.txt"), "1\n");
    let running = start_on(&fixture, &root);
    let changes = [
        "aux.txt Modified",
        "big.bin Untracked",
        "con/a.txt Untracked",
        "even.bin Untracked",
    ];
    changes_become(&running, &changes);
    include_all(&running);
    running.host.settings.set("git.warn-large-files", 1);
    commit(&running, "Large", COMMIT);
    assert_eq!(found(&running), ["big.bin Large(1)", "con/a.txt Name"]);
    running.host.settings.set("git.warn-large-files", 0);
    commit(&running, "Large", COMMIT);
    assert_eq!(found(&running), ["con/a.txt Name"]);
    running.host.settings.set("git.warn-names", false);
    commit(&running, "Large", COMMIT);
    assert!(is_committed(&running));
}

/// GT-54: a commit on no branch waits for a word of the person, and so does one in a rebase, of all that is there.
#[test]
fn g40_gt54_a_commit_on_no_branch() {
    let fixture = Fixture::new();
    let root = fixture.repository("detached");
    fixture.git(&root, &["switch", "-q", "--detach"]);
    write(&root.join("a.txt"), "changed\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    running.settled();
    commit(&running, "Lost", COMMIT);
    assert_eq!(found(&running), [" NoBranch"]);
    assert_eq!(count(&fixture, &root), "1");
    running.host.settings.set("git.warn-no-branch", false);
    commit(&running, "Lost", COMMIT);
    assert!(is_committed(&running));
}

#[test]
fn g40_gt54_a_commit_in_a_rebase() {
    let fixture = Fixture::new();
    let root = fixture.repository("rebase");
    fixture.git(&root, &["switch", "-q", "-c", "topic"]);
    write(&root.join("a.txt"), "one\nTOPIC\nthree\n");
    fixture.git(&root, &["commit", "-q", "-am", "topic"]);
    fixture.git(&root, &["switch", "-q", "main"]);
    write(&root.join("a.txt"), "one\nMAIN\nthree\n");
    fixture.git(&root, &["commit", "-q", "-am", "main"]);
    fixture.git(&root, &["switch", "-q", "topic"]);
    let rebasing = fixture.git_output(&root, &["rebase", "main"]);
    assert!(!rebasing.status.success());
    write(&root.join("a.txt"), "one\nBOTH\nthree\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Conflicted"]);
    running.settled();
    let before = count(&fixture, &root);
    commit(&running, "In a rebase", COMMIT);
    assert_eq!(found(&running), [" InRebase"]);
    assert_eq!(count(&fixture, &root), before);
    commit(&running, "In a rebase", ANYWAY);
    assert!(is_committed(&running));
    assert_ne!(count(&fixture, &root), before);
}

/// What the core is asked, and its answer to the last question.
fn asked(running: &Running) -> String {
    let log = running.host.take_log().into_iter();
    let mut asked = log.filter(|line| line.starts_with("prepare "));
    asked.next().expect("the core is asked")
}

fn answer(running: &Running, request: &str, found: &[&str]) {
    let found = found.iter().map(|line| (*line).to_owned()).collect();
    let args = vec![
        Argument::new("request", request),
        Argument::new("found", Value::Texts(found)),
    ];
    running.command("git.commit-prepared", args).unwrap();
}

/// GT-52, GT-53: a commit waits for the steps of the core; of the notes only the ones in new lines count, an error counts
/// everywhere. Commit Anyway asks nobody, and pushes as the commit it stands for.
#[test]
fn g40_gt53_the_steps_come_before_the_commit() {
    let fixture = Fixture::new();
    let root = fixture.repository("steps");
    write(&root.join("a.txt"), "one\nTWO\nthree\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    for step in [Step::Format, Step::Notes] {
        running.command(step.command(), Vec::new()).unwrap();
    }
    running.host.take_log();
    commit(&running, "Checked", COMMIT);
    assert_eq!(asked(&running), "prepare [a.txt] [] [format notes] 1");
    assert!(running.git.commit().lock().busy, "it waits");
    assert_eq!(count(&fixture, &root), "1");
    // Not the answer to this question.
    answer(&running, "0", &[]);
    assert_eq!(count(&fixture, &root), "1");
    let notes = ["note\ta.txt\t1\tTODO old", "note\ta.txt\t2\tTODO new"];
    answer(&running, "1", &notes);
    assert_eq!(found(&running), ["a.txt:2 Note(\"TODO new\")"]);
    assert!(!running.git.commit().lock().busy);

    commit(&running, "Checked", COMMIT);
    assert_eq!(asked(&running), "prepare [a.txt] [] [format notes] 2");
    answer(
        &running,
        "2",
        &["error\ta.txt\t1\twrong", "failed\ta.txt\t0\tno rule"],
    );
    let expected = ["a.txt:1 Error(\"wrong\")", "a.txt NotPrepared(\"no rule\")"];
    assert_eq!(found(&running), expected);
    assert_eq!(count(&fixture, &root), "1");

    running.command(ANYWAY, Vec::new()).unwrap();
    assert!(is_committed(&running));
    let log = running.host.take_log();
    assert!(
        !log.iter().any(|line| line.starts_with("prepare ")),
        "{log:?}"
    );
    assert_eq!(count(&fixture, &root), "2");

    // Nothing is found: the commit is made.
    write(&root.join("a.txt"), "one\ntwo\nthree\n");
    running.settled();
    changes_become(&running, &["a.txt Modified"]);
    commit(&running, "Clean", COMMIT);
    assert_eq!(asked(&running), "prepare [a.txt] [] [format notes] 3");
    answer(&running, "3", &["note\ta.txt\t1\tTODO old"]);
    assert!(is_committed(&running));
    assert_eq!(count(&fixture, &root), "3");
}

/// GT-52: the steps that are on are there in the next run of the project.
#[test]
fn g40_the_steps_are_kept() {
    let fixture = Fixture::new();
    let root = fixture.repository("kept");
    let running = start_on(&fixture, &root);
    let steps = |running: &Running| -> Vec<Step> {
        running.git.commit().lock().steps.iter().copied().collect()
    };
    assert!(steps(&running).is_empty(), "none at first");
    running.command("git.check-errors", Vec::new()).unwrap();
    running.command("git.check-imports", Vec::new()).unwrap();
    running.command("git.check-notes", Vec::new()).unwrap();
    running.command("git.check-notes", Vec::new()).unwrap();
    assert_eq!(steps(&running), [Step::Imports, Step::Errors]);
    running.git.commit().set_steps(Default::default());
    running.git.read_steps();
    assert_eq!(steps(&running), [Step::Imports, Step::Errors]);
}

/// G40, RN-81: a test that failed holds the commit back, although its file is not in it, and so does what did not end well;
/// without a word about them the commit is made.
#[test]
fn g40_rn81_a_failed_test_holds_the_commit_back() {
    let fixture = Fixture::new();
    let root = fixture.repository("tests");
    write(&root.join("a.txt"), "one\nTWO\nthree\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    running.command(Step::Tests.command(), Vec::new()).unwrap();
    running.host.take_log();
    commit(&running, "Tested", COMMIT);
    assert_eq!(asked(&running), "prepare [a.txt] [] [tests] 1");
    let lines = [
        "test\tsrc/shop.test.ts\t3\tShop › adds",
        "test\t\t0\t“api” ended with code 1",
        "test\ta.txt\t0\tShop",
    ];
    answer(&running, "1", &lines);
    let expected = [
        "src/shop.test.ts:3 Test(\"Shop › adds\")",
        " Test(\"“api” ended with code 1\")",
        "a.txt Test(\"Shop\")",
    ];
    assert_eq!(found(&running), expected);
    assert_eq!(count(&fixture, &root), "1");
    commit(&running, "Tested", COMMIT);
    answer(&running, "2", &[]);
    assert!(is_committed(&running));
}

/// G40, G51: a test that failed is said once when the commit goes into several repositories.
#[test]
fn g40_g51_a_failed_test_is_said_once() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/ui");
    write(&root.join("a.txt"), "changed\n");
    write(&library.join("a.txt"), "changed\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    eventually(|| !running.git.commit().lock().elsewhere().is_empty());
    running.git.commit().toggle("file:ui/a.txt");
    running.command(Step::Tests.command(), Vec::new()).unwrap();
    commit(&running, "Both", COMMIT);
    answer(&running, "1", &["test\tui/a.test.ts\t3\tadds"]);
    assert_eq!(found(&running), ["ui/a.test.ts:3 Test(\"adds\")"]);
    assert_eq!(count(&fixture, &root), "1");
    assert_eq!(count(&fixture, &library), "1");
}
