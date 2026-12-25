//! Git ▸ of a file (G4, UI-71, GT-22, GT-32, docs/decisions/0196) on real repositories: what Commit File… chooses, what
//! Add puts into the index, what Rollback… asks about. The submenu itself is in `tests/git_views/files.rs`.

use std::path::PathBuf;

use webcyclone_builtin_git::{
    files::{ADD, COMMIT, ROLLBACK},
    repository::Operation,
};
use webcyclone_core::api::{commands::Argument, values::Value};

use super::{
    commit::{changes_become, start_on, status},
    support::{Fixture, Running, write},
};

const CONFIRM: &str = "git.confirm-rollback";

/// `a.txt` and `src/b.txt` are changed, `src/n.txt` and what is in `new` are not in git, `src/same.txt` is as in HEAD.
fn changed(fixture: &Fixture) -> PathBuf {
    let root = fixture.repository("files");
    fixture.commit(&root, "src/b.txt", "b\n", "b");
    fixture.commit(&root, "src/same.txt", "same\n", "same");
    write(&root.join("a.txt"), "changed\n");
    write(&root.join("src/b.txt"), "changed\n");
    write(&root.join("src/n.txt"), "n\n");
    write(&root.join("new/deep/x.txt"), "x\n");
    write(&root.join("new/y.txt"), "y\n");
    root
}

fn started(fixture: &Fixture, root: &std::path::Path) -> Running {
    let running = start_on(fixture, root);
    changes_become(
        &running,
        &[
            "a.txt Modified",
            "new/deep/x.txt Untracked",
            "new/y.txt Untracked",
            "src/b.txt Modified",
            "src/n.txt Untracked",
        ],
    );
    running.host.take_log();
    running
}

fn row(path: &str) -> Vec<Argument> {
    vec![Argument::new("element", path)]
}

/// Several rows of the tree, as the window gives them: the one of the keys too.
fn rows(paths: &[&str]) -> Vec<Argument> {
    let all = paths.iter().map(|path| (*path).to_owned()).collect();
    vec![
        Argument::new("element", paths[0]),
        Argument::new("elements", Value::Texts(all)),
    ]
}

fn chosen(running: &Running) -> Vec<String> {
    let changes = running.git.commit().lock().chosen_changes().into_iter();
    changes.map(|change| change.in_project).collect()
}

/// GT-32: the window Commit opens with the focus and the changes of the selected files, what else was chosen is not any
/// more; a directory has everything in it, the root the whole project, and a tab gives the path of its file. The cursor
/// is at the first of them, its directories expanded. Without a change nothing is chosen anew and nothing opens.
#[test]
fn g4_gt32_commit_file_chooses_only_the_changes_of_these_files() {
    let fixture = Fixture::new();
    let root = changed(&fixture);
    let running = started(&fixture, &root);
    let commit = running.git.commit();
    assert_eq!(chosen(&running), ["a.txt", "src/b.txt"], "as it opens");
    commit.set_all_expanded(false);

    running.command(COMMIT, row("src/b.txt")).unwrap();
    assert_eq!(chosen(&running), ["src/b.txt"]);
    let shown = "show git.commit-window with focus";
    assert_eq!(running.host.take_log(), [shown]);
    {
        let mut state = commit.lock();
        assert_eq!(state.cursor.as_deref(), Some("file:src/b.txt"));
        let rows = state.rows();
        assert!(rows.position("file:src/b.txt").is_some(), "in sight");
    }

    running.command(COMMIT, row("src/same.txt")).unwrap();
    assert_eq!(
        running.the_told(),
        "git.nothing-to-commit: There is nothing to commit in src/same.txt"
    );
    assert_eq!(chosen(&running), ["src/b.txt"], "as it was");
    assert!(running.host.take_log().is_empty(), "nothing opens");

    running.command(COMMIT, row("src")).unwrap();
    assert_eq!(chosen(&running), ["src/b.txt", "src/n.txt"]);
    running
        .command(COMMIT, rows(&["src/n.txt", "a.txt"]))
        .unwrap();
    assert_eq!(chosen(&running), ["a.txt", "src/n.txt"]);
    let absolute = root.canonicalize().unwrap().join("src/b.txt");
    let of_a_tab = Argument::new("path", absolute.to_str().unwrap());
    running.command(COMMIT, vec![of_a_tab]).unwrap();
    assert_eq!(chosen(&running), ["src/b.txt"]);
    running.command(COMMIT, row("")).unwrap();
    assert_eq!(chosen(&running).len(), 5);
}

/// GT-32: during a merge git commits every tracked change: the window opens, and only a file that is not in git is chosen
/// or left out.
#[test]
fn g4_gt32_commit_file_while_a_merge_waits() {
    let fixture = Fixture::new();
    let root = changed(&fixture);
    let running = started(&fixture, &root);
    running.git.commit().set_operation(Some(Operation::Merge));
    running.command(COMMIT, row("src")).unwrap();
    assert_eq!(chosen(&running), ["a.txt", "src/b.txt", "src/n.txt"]);
    running.git.commit().set_operation(None);
    assert_eq!(
        chosen(&running),
        ["a.txt", "src/b.txt", "src/n.txt"],
        "nothing was left out behind the back of the person"
    );
}

/// G4, UI-71: Add puts the new files of the selected rows into the index and leaves the changed ones out of it; a file of
/// a new directory goes alone, and a sign of a pattern in a name is only a sign.
#[test]
fn g4_ui71_add_takes_the_new_files_only() {
    let fixture = Fixture::new();
    let root = changed(&fixture);
    write(&root.join("src/[bn].txt"), "signs\n");
    let running = start_on(&fixture, &root);
    changes_become(
        &running,
        &[
            "a.txt Modified",
            "new/deep/x.txt Untracked",
            "new/y.txt Untracked",
            "src/[bn].txt Untracked",
            "src/b.txt Modified",
            "src/n.txt Untracked",
        ],
    );
    running.command(ADD, row("src/[bn].txt")).unwrap();
    running.command(ADD, row("new/deep/x.txt")).unwrap();
    assert_eq!(
        status(&fixture, &root),
        [
            " M a.txt",
            "A  new/deep/x.txt",
            "A  src/[bn].txt",
            " M src/b.txt",
            "?? new/y.txt",
            "?? src/n.txt",
        ]
    );
    assert!(running.told().is_empty(), "the colors say it");

    running.command(ADD, rows(&["a.txt", "src"])).unwrap();
    let after = status(&fixture, &root);
    assert!(after.contains(&"A  src/n.txt".to_owned()), "{after:?}");
    assert!(after.contains(&" M a.txt".to_owned()), "{after:?}");
    assert!(after.contains(&" M src/b.txt".to_owned()), "{after:?}");
    running.command(ADD, row("a.txt")).unwrap();
    assert_eq!(
        running.the_told(),
        "git.nothing-to-add: Git has no new files to add in a.txt"
    );
}

/// G4, UI-71: Rollback… asks about the tracked changes of the selected files, as the window Commit does, and not while a
/// merge waits.
#[test]
fn g4_ui71_rollback_asks_about_the_selected_files() {
    let fixture = Fixture::new();
    let root = changed(&fixture);
    let running = started(&fixture, &root);
    running.command(ROLLBACK, row("src")).unwrap();
    let asked = format!(
        "confirm {CONFIRM} count=1 files=src/b.txt -> git.rollback-confirmed paths=src/b.txt"
    );
    assert_eq!(running.host.take_log(), [asked]);
    let paths = Argument::new("paths", "src/b.txt");
    running.confirmed(CONFIRM, vec![paths]).unwrap();
    assert_eq!(
        status(&fixture, &root),
        [
            " M a.txt",
            "?? new/deep/x.txt",
            "?? new/y.txt",
            "?? src/n.txt",
        ]
    );
    running.told();
    running.command(ROLLBACK, row("src/n.txt")).unwrap();
    assert!(running.the_told().starts_with("git.nothing-to-roll-back: "));
    running.git.commit().set_operation(Some(Operation::Merge));
    running.command(ROLLBACK, row("a.txt")).unwrap();
    assert!(running.the_told().starts_with("git.not-during-operation: "));
    assert!(running.host.take_log().is_empty(), "nothing asked");
}

/// G4: a project without a repository: each says so and does nothing else.
#[test]
fn g4_without_a_repository_the_commands_say_so() {
    let fixture = Fixture::new();
    let root = fixture.path("plain");
    write(&root.join("a.txt"), "a\n");
    let running = start_on(&fixture, &root);
    for command in [COMMIT, ADD, ROLLBACK] {
        running.command(command, row("a.txt")).unwrap();
        let told = running.the_told();
        assert!(
            told.starts_with("git.no-repository-commit-window: "),
            "{command}: {told}"
        );
    }
    assert!(running.host.take_log().is_empty());
}
