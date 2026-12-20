//! Shelve and the tab Shelf of the window Commit (UI-27, step 6b, docs/decisions/0153) on real repositories: Shelve
//! puts away exactly the checked files, an untracked one too, with the message of the commit or the one of the field;
//! without a checked file every change of the tracked files; the shelf reads the entries with their branch and their
//! files; Unshelve, Unshelve and Drop and Drop of the selected entry; a row of a file opens its difference.

use webcyclone_builtin_git::{
    commit::{
        DROP_SHELVED, SHELVE, SHELVE_WITH_MESSAGE, SHOW_SHELVED_DIFF, UNSHELVE, UNSHELVE_AND_DROP,
    },
    shelf::{self, ShelvedKind},
    stash,
};
use webcyclone_core::{api::commands::Argument, testing::wait};

use super::{
    branching::start_in,
    support::{Fixture, Running, Start, write},
};

fn element(row: &str) -> Vec<Argument> {
    vec![Argument::new("element", row)]
}

/// The entries of the stash as the shelf reads them.
fn entries(running: &Running) -> Vec<shelf::ShelvedEntry> {
    let source = shelf::source(&running.git);
    wait(source.entries()).unwrap().expect("a repository")
}

fn files(running: &Running, id: &str) -> Vec<shelf::ShelvedFile> {
    wait(shelf::source(&running.git).files(id)).unwrap()
}

/// The entries of the stash as the shelf reads them, and the files of each: `message on branch: path kind`.
fn shelf(running: &Running) -> Vec<String> {
    let mut lines = Vec::new();
    for entry in entries(running) {
        let files: Vec<String> = files(running, &entry.id)
            .into_iter()
            .map(|file| format!("{} {:?}", file.path, file.kind))
            .collect();
        lines.push(format!(
            "{} on {}: {}",
            entry.message,
            entry.branch.unwrap_or_default(),
            files.join(", ")
        ));
    }
    lines
}

fn changes(running: &Running) -> Vec<String> {
    let state = running.git.commit().lock();
    let Some(tree) = &state.tree else {
        return Vec::new();
    };
    tree.changes()
        .iter()
        .map(|change| format!("{} {:?}", change.in_project, change.kind))
        .collect()
}

fn changes_become(running: &Running, expected: &[&str]) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while changes(running) != expected {
        assert!(
            std::time::Instant::now() < deadline,
            "the changes are {:?}, expected {expected:?}",
            changes(running)
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// UI-27 (decision 57): Shelve takes the checked files and leaves the others; an untracked file that is checked goes
/// with them; the message is the one of the commit. Without a message the field asks for one, with what is to be put
/// away; without a checked file every change of the tracked files goes, the untracked ones stay.
#[test]
fn ui27_shelve_puts_away_the_checked_files() {
    let fixture = Fixture::new();
    let root = fixture.repository("shelve");
    fixture.commit(&root, "b.txt", "b\n", "b");
    write(&root.join("a.txt"), "one\nTWO\nthree\n");
    write(&root.join("b.txt"), "B\n");
    write(&root.join("n.txt"), "new\n");
    write(&root.join("left.txt"), "left\n");
    let running = start_in(&fixture, &root, Start::default());
    changes_become(
        &running,
        &[
            "a.txt Modified",
            "b.txt Modified",
            "left.txt Untracked",
            "n.txt Untracked",
        ],
    );
    let commit = running.git.commit();
    commit.toggle("file:b.txt");
    commit.toggle("file:n.txt");
    commit.set_message("Half of it".into());
    running.command(SHELVE, Vec::new()).unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with("git.stashed: Stashed the changes: stash@{0}: On main: Half of it"),
        "{told}"
    );
    assert_eq!(
        shelf(&running),
        ["Half of it on main: a.txt Modified, n.txt Untracked"]
    );
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "one\ntwo\nthree\n"
    );
    assert!(
        !root.join("n.txt").exists(),
        "the checked untracked file went with it"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("b.txt")).unwrap(),
        "B\n",
        "not checked: stays"
    );
    assert!(root.join("left.txt").exists());
    assert_eq!(
        commit.lock().message,
        "Half of it",
        "the message stays for the commit"
    );

    // Without a message: the field, with the files to put away.
    running.settled();
    changes_become(&running, &["b.txt Modified", "left.txt Untracked"]);
    commit.set_message(String::new());
    running.command(SHELVE, Vec::new()).unwrap();
    assert_eq!(
        running.host.take_log(),
        ["ask-text git.shelve-message \"\""]
    );
    let answer = vec![
        Argument::new("text", "  The rest  "),
        Argument::new("paths", "b.txt"),
        Argument::new("untracked", "false"),
    ];
    running.command(SHELVE_WITH_MESSAGE, answer).unwrap();
    assert!(
        running
            .the_told()
            .starts_with("git.stashed: Stashed the changes: stash@{0}: On main: The rest")
    );
    assert_eq!(std::fs::read_to_string(root.join("b.txt")).unwrap(), "b\n");

    // Nothing checked: every change of the tracked files.
    running.settled();
    write(&root.join("a.txt"), "ONE\n");
    write(&root.join("b.txt"), "BB\n");
    running.settled();
    changes_become(
        &running,
        &["a.txt Modified", "b.txt Modified", "left.txt Untracked"],
    );
    commit.set_all(false);
    commit.set_message("All".into());
    running.command(SHELVE, Vec::new()).unwrap();
    let _ = running.the_told();
    assert_eq!(
        shelf(&running)[0],
        "All on main: a.txt Modified, b.txt Modified"
    );
    assert!(
        root.join("left.txt").exists(),
        "an untracked file that is not checked stays"
    );
}

/// UI-27 (decision 56): the actions of the selected entry of the shelf: Unshelve applies it and keeps it, Unshelve and
/// Drop applies it and drops it, Drop asks first and drops it; a row of a file shows its difference against the commit
/// it was shelved on; without a row nothing is done. A conflict of an apply is told as Unstash tells it.
#[test]
fn ui27_unshelve_unshelve_and_drop_drop_and_the_difference_of_a_file() {
    let fixture = Fixture::new();
    let root = fixture.repository("unshelve");
    let running = start_in(&fixture, &root, Start::default());
    write(&root.join("a.txt"), "one\nTWO\nthree\n");
    running.settled();
    running
        .command(stash::CREATE, vec![Argument::new("text", "Second")])
        .unwrap();
    let _ = running.the_told();
    write(&root.join("a.txt"), "ONE\ntwo\nthree\n");
    running.settled();
    running
        .command(stash::CREATE, vec![Argument::new("text", "First")])
        .unwrap();
    let _ = running.the_told();
    let listed = entries(&running);
    let messages: Vec<&str> = listed.iter().map(|entry| entry.message.as_str()).collect();
    assert_eq!(messages, ["First", "Second"]);
    assert_eq!(listed[0].branch.as_deref(), Some("main"));
    let files = files(&running, &listed[0].id);
    assert_eq!(files.len(), 1);
    assert_eq!(
        (files[0].path.as_str(), files[0].kind),
        ("a.txt", ShelvedKind::Modified)
    );
    let (first, second) = (listed[0].id.clone(), listed[1].id.clone());

    running.command(UNSHELVE, Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.no-shelved-selected: "));
    running.command(UNSHELVE, element(&first)).unwrap();
    assert!(
        running
            .the_told()
            .starts_with("git.stash-applied: Applied stash@{0}: On main: First")
    );
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "ONE\ntwo\nthree\n"
    );
    assert_eq!(entries(&running).len(), 2, "it stays");

    // Applied over its own changes: a conflict, told with its files; the entry stays.
    // Next to the line of Second, not to the one of First: Second meets a conflict, First does not.
    write(&root.join("a.txt"), "one\ntwo\nthree, mine\n");
    running.settled();
    fixture.git(&root, &["commit", "-q", "-am", "mine"]);
    running.settled();
    running
        .command(
            UNSHELVE_AND_DROP,
            element(&shelf::file_row(&second, "a.txt")),
        )
        .unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.stash-conflict-kept: "), "{told}");
    assert_eq!(entries(&running).len(), 2);
    fixture.git(&root, &["reset", "-q", "--hard"]);
    running.settled();

    running.command(UNSHELVE_AND_DROP, element(&first)).unwrap();
    assert!(
        running
            .the_told()
            .starts_with("git.stash-popped: Applied and dropped stash@{0}: On main: First")
    );
    assert_eq!(entries(&running).len(), 1);
    fixture.git(&root, &["reset", "-q", "--hard"]);
    running.settled();

    running
        .command(SHOW_SHELVED_DIFF, element(&second))
        .unwrap();
    assert!(
        running
            .the_told()
            .starts_with("git.no-shelved-file-selected: ")
    );
    running
        .command(
            SHOW_SHELVED_DIFF,
            element(&shelf::file_row(&second, "a.txt")),
        )
        .unwrap();
    let log = running.host.take_log();
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(log[0].starts_with("open-view git.diff "), "{log:?}");
    assert!(
        log[0].contains(&second),
        "the difference of the commit of the entry: {log:?}"
    );

    running.command(DROP_SHELVED, element(&second)).unwrap();
    let log = running.host.take_log();
    assert_eq!(
        log,
        [format!(
            "confirm git.stash-confirm-drop stash=stash@{{0}}: On main: Second -> git.stash-drop-confirmed stash={second}"
        )]
    );
    running
        .confirmed(
            stash::CONFIRM_DROP,
            vec![Argument::new("stash", second.as_str())],
        )
        .unwrap();
    assert!(running.the_told().starts_with("git.stash-dropped: "));
    assert!(entries(&running).is_empty());
}
