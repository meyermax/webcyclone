//! The new files (G6, GT-29, GT-30, GT-31, docs/decisions/0196) on real repositories: each file of a new directory by
//! itself, Add of what the repository ignores, the lines of `.gitignore` and of `.git/info/exclude`.

use std::path::{Path, PathBuf};

use webcyclone_builtin_git::{
    commit::{COMMIT, Said},
    files::{ADD, ADD_SELECTED, EXCLUDE, EXCLUDE_SELECTED, IGNORE, IGNORE_SELECTED},
};
use webcyclone_core::api::{commands::Argument, values::Value};

use super::{
    commit::{changes_become, commit, start_on, status},
    support::{Fixture, Running, write},
};

const CONFIRM: &str = "git.confirm-add-ignored";

fn row(path: &str) -> Vec<Argument> {
    vec![Argument::new("element", path)]
}

fn on_the_disk(root: &Path, path: &str) -> String {
    std::fs::read_to_string(root.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// `new` has nothing that git tracks and two files, `src` has a new file beside a tracked one.
fn with_new_files(fixture: &Fixture) -> PathBuf {
    let root = fixture.repository("new files");
    fixture.commit(&root, "src/a.ts", "a\n", "a");
    write(&root.join("new/deep/x.txt"), "x\n");
    write(&root.join("new/y.txt"), "y\n");
    write(&root.join("src/n.txt"), "n\n");
    root
}

const NEW: [&str; 3] = [
    "new/deep/x.txt Untracked",
    "new/y.txt Untracked",
    "src/n.txt Untracked",
];

/// GT-30: the window Commit has each file of a new directory, and one of them is committed alone; the tree of the project
/// has one color for the directory until git tracks something there, and what is ignored in it has its own.
#[test]
fn g6_gt30_one_file_of_a_new_directory_is_committed() {
    let fixture = Fixture::new();
    let root = with_new_files(&fixture);
    fixture.commit(&root, ".gitignore", "*.log\n", "ignore");
    write(&root.join("new/run.log"), "log\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &NEW);
    running.statuses_become(&[
        "new untracked",
        "new/run.log ignored",
        "src/n.txt untracked",
    ]);

    running.git.commit().toggle("file:new/deep/x.txt");
    let said = commit(&running, "One of two", COMMIT);
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    let shown = fixture.git(&root, &["show", "--format=", "--name-only", "HEAD"]);
    assert_eq!(shown, "new/deep/x.txt");
    changes_become(&running, &NEW[1..]);
    running.statuses_become(&[
        "new/run.log ignored",
        "new/y.txt untracked",
        "src/n.txt untracked",
    ]);
}

/// GT-30: a project in a directory of the repository where git tracks nothing yet: its files are new, not the project.
#[test]
fn g6_gt30_a_new_project_in_a_repository() {
    let fixture = Fixture::new();
    let root = fixture.repository("whole");
    write(&root.join("app/a.ts"), "a\n");
    write(&root.join("app/new/b.ts"), "b\n");
    write(&root.join("other/c.ts"), "c\n");
    let running = start_on(&fixture, &root.join("app"));
    changes_become(&running, &["a.ts Untracked", "new/b.ts Untracked"]);
    running.statuses_become(&["a.ts untracked", "new untracked"]);
}

/// GT-29: Add puts the new files into the index at once and asks about the ones the repository ignores; after the answer
/// they go in by force, a directory with what is in it. The window Commit does it for its selected row.
#[test]
fn g6_gt29_add_asks_about_ignored_files() {
    let fixture = Fixture::new();
    let root = with_new_files(&fixture);
    fixture.commit(&root, ".gitignore", "*.log\ndist/\n", "ignore");
    write(&root.join("debug.log"), "log\n");
    write(&root.join("dist/x.js"), "x\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &NEW);
    running.host.take_log();

    let both = vec!["debug.log".to_owned(), "src/n.txt".to_owned()];
    let both = vec![
        Argument::new("element", "debug.log"),
        Argument::new("elements", Value::Texts(both)),
    ];
    running.command(ADD, both).unwrap();
    let asked =
        format!("confirm {CONFIRM} count=1 files=debug.log -> git.add-ignored paths=debug.log");
    assert_eq!(running.host.take_log(), [asked]);
    let new = ["?? new/deep/x.txt", "?? new/y.txt"];
    assert_eq!(
        status(&fixture, &root),
        [&["A  src/n.txt"], &new[..]].concat()
    );
    let paths = Argument::new("paths", "debug.log");
    running.confirmed(CONFIRM, vec![paths]).unwrap();
    let added = ["A  debug.log", "A  src/n.txt"];
    assert_eq!(status(&fixture, &root), [&added[..], &new].concat());

    let window = running.git.commit();
    window.set_cursor(Some("ignored:dist/".into()));
    running.command(ADD_SELECTED, Vec::new()).unwrap();
    let asked = format!("confirm {CONFIRM} count=1 files=dist/ -> git.add-ignored paths=dist/");
    assert_eq!(running.host.take_log(), [asked]);
    let paths = Argument::new("paths", "dist/");
    running.confirmed(CONFIRM, vec![paths]).unwrap();
    let after = status(&fixture, &root);
    assert!(after.contains(&"A  dist/x.js".to_owned()), "{after:?}");

    window.set_cursor(Some("directory:section:untracked:new".into()));
    running.command(ADD_SELECTED, Vec::new()).unwrap();
    assert!(status(&fixture, &root).contains(&"A  new/y.txt".to_owned()));
    assert!(running.told().is_empty() && running.host.take_log().is_empty());
}

/// GT-31: Add to .gitignore makes the file in the root of the project and writes to the nearest one there is; a new
/// directory is one line, and a file that git tracks none.
#[test]
fn g6_gt31_the_lines_of_gitignore() {
    let fixture = Fixture::new();
    let root = with_new_files(&fixture);
    write(&root.join("odd [1].txt"), "odd\n");
    let running = start_on(&fixture, &root);
    changes_become(
        &running,
        &[&NEW[..2], &["odd [1].txt Untracked"], &NEW[2..]].concat(),
    );

    running.command(IGNORE, row("new")).unwrap();
    assert_eq!(on_the_disk(&root, ".gitignore"), "/new/\n");
    let rest = [".gitignore Untracked", "odd [1].txt Untracked", NEW[2]];
    changes_become(&running, &rest);
    running.command(IGNORE, row("odd [1].txt")).unwrap();
    assert_eq!(on_the_disk(&root, ".gitignore"), "/new/\n/odd \\[1].txt\n");
    changes_become(&running, &[".gitignore Untracked", NEW[2]]);

    write(&root.join("src/.gitignore"), "# mine");
    let window = running.git.commit();
    window.set_cursor(Some("file:src/n.txt".into()));
    running.command(IGNORE_SELECTED, Vec::new()).unwrap();
    assert_eq!(on_the_disk(&root, "src/.gitignore"), "# mine\n/n.txt\n");
    let left = [".gitignore Untracked", "src/.gitignore Untracked"];
    changes_become(&running, &left);
    assert!(running.told().is_empty(), "the rows say it");

    running.command(IGNORE, row("src/a.ts")).unwrap();
    assert_eq!(
        running.the_told(),
        "git.nothing-to-ignore: There are no new files to ignore in src/a.ts: a file that Git tracks is not ignored"
    );
}

/// GT-31: a project in a directory of the repository writes to the `.gitignore` above it, from the directory of that file;
/// `.git/info/exclude` has the lines from the root of the repository, and git sees neither as a change of the project.
#[test]
fn g6_gt31_a_project_in_a_directory_of_the_repository() {
    let fixture = Fixture::new();
    let root = fixture.repository("above");
    fixture.commit(&root, ".gitignore", "*.log\n", "ignore");
    fixture.commit(&root, "app/a.ts", "a\n", "a");
    write(&root.join("app/b.ts"), "b\n");
    write(&root.join("app/c.ts"), "c\n");
    write(&root.join("app/d.ts"), "d\n");
    let running = start_on(&fixture, &root.join("app"));
    changes_become(
        &running,
        &["b.ts Untracked", "c.ts Untracked", "d.ts Untracked"],
    );
    running.command(IGNORE, row("b.ts")).unwrap();
    assert_eq!(on_the_disk(&root, ".gitignore"), "*.log\n/app/b.ts\n");
    changes_become(&running, &["c.ts Untracked", "d.ts Untracked"]);

    running.command(EXCLUDE, row("c.ts")).unwrap();
    changes_become(&running, &["d.ts Untracked"]);
    let window = running.git.commit();
    window.set_cursor(Some("section:untracked".into()));
    running.command(EXCLUDE_SELECTED, Vec::new()).unwrap();
    changes_become(&running, &[]);
    let exclude = on_the_disk(&root, ".git/info/exclude");
    assert!(exclude.ends_with("\n/app/c.ts\n/app/d.ts\n"), "{exclude}");
    assert_eq!(status(&fixture, &root), [" M .gitignore"]);
}

/// GT-31: a file that cannot be written is said, with its path and the reason.
#[test]
fn g6_gt31_what_is_not_written_is_said() {
    let fixture = Fixture::new();
    let root = with_new_files(&fixture);
    std::fs::remove_file(root.join(".git/info/exclude")).unwrap();
    let running = start_on(&fixture, &root);
    changes_become(&running, &NEW);
    running.command(EXCLUDE, row("src/n.txt")).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.not-ignored: "), "{told}");
    assert!(told.contains("info/exclude was not changed: "), "{told}");
    changes_become(&running, &NEW);
}
