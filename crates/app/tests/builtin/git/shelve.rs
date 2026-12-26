//! Shelve and the tab Shelf of the window Commit (UI-27, step 6b, docs/decisions/0153) on real repositories: Shelve
//! puts away exactly the checked files, an untracked one too, with the message of the commit or the one of the field;
//! without a checked file every change of the tracked files; the shelf reads the entries with their branch and their
//! files; Unshelve, Unshelve and Drop and Drop of the selected entry; a row of a file opens its difference.

use webcyclone_builtin_git::{
    commit::{
        DROP_SHELVED, SHELVE, SHELVE_WITH_MESSAGE, SHOW_SHELVED_DIFF, UNSHELVE, UNSHELVE_AND_DROP,
    },
    diff::{self, DiffKey, Difference},
    shelf::{self, ShelvedKind, commands},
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

/// How many entries the stash has: the ones that were dropped lately are listed too (G41).
fn in_the_stash(running: &Running) -> usize {
    let entries = entries(running).into_iter();
    let there = entries.filter(|entry| entry.state != shelf::ShelvedState::Deleted);
    there.count()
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

/// UI-27, G41: what `git rm` and `git mv` did goes into the shelf as well as everything else, with a new file and without
/// one, and comes back: git itself takes no name that its index does not have.
#[test]
fn g41_ui27_shelve_puts_away_a_deletion_that_is_staged() {
    for with_a_new_file in [false, true] {
        let fixture = Fixture::new();
        let root = fixture.repository("shelve-staged");
        fixture.commit(&root, "b.txt", "b\n", "b");
        fixture.commit(&root, "c.txt", "c\nc\nc\n", "c");
        fixture.git(&root, &["rm", "-q", "b.txt"]);
        fixture.git(&root, &["mv", "c.txt", "d.txt"]);
        write(&root.join("a.txt"), "one\nTWO\nthree\n");
        write(&root.join("n.txt"), "new\n");
        let running = start_in(&fixture, &root, Start::default());
        let all = [
            "a.txt Modified",
            "b.txt Deleted",
            "d.txt Renamed { from: \"c.txt\" }",
            "n.txt Untracked",
        ];
        changes_become(&running, &all);
        let commit = running.git.commit();
        if with_a_new_file {
            commit.toggle("file:n.txt");
        }
        commit.set_message("The staged".into());
        running.command(SHELVE, Vec::new()).unwrap();
        let told = running.the_told();
        assert!(told.starts_with("git.stashed: "), "{told}");
        let left: &[&str] = match with_a_new_file {
            true => &[],
            false => &["n.txt Untracked"],
        };
        running.settled();
        changes_become(&running, left);
        assert_eq!(in_the_stash(&running), 1);
        assert_eq!(std::fs::read_to_string(root.join("b.txt")).unwrap(), "b\n");
        assert!(root.join("c.txt").exists() && !root.join("d.txt").exists());

        fixture.git(&root, &["stash", "pop", "-q"]);
        assert!(!root.join("b.txt").exists() && !root.join("c.txt").exists());
        let moved = std::fs::read_to_string(root.join("d.txt")).unwrap();
        assert_eq!(moved, "c\nc\nc\n");
        assert!(root.join("n.txt").exists());
    }
}

/// UI-27, G41: when git puts nothing away, what was staged is staged as before: the deletions came back into the index
/// for a moment only.
#[test]
fn g41_ui27_a_shelve_that_fails_leaves_the_index_as_it_was() {
    let fixture = Fixture::new();
    let root = fixture.repository("shelve-fails");
    fixture.commit(&root, "b.txt", "b\n", "b");
    fixture.commit(&root, "c.txt", "c\nc\nc\n", "c");
    fixture.git(&root, &["rm", "-q", "b.txt"]);
    fixture.git(&root, &["mv", "c.txt", "d.txt"]);
    write(&root.join("a.txt"), "one\nTWO\nthree\n");
    // Somebody else writes the stash: git makes the entry and cannot keep it.
    write(&root.join(".git/refs/stash.lock"), "");
    let index = || fixture.git(&root, &["ls-files", "--stage"]);
    let staged = index();
    let running = start_in(&fixture, &root, Start::default());
    let all = [
        "a.txt Modified",
        "b.txt Deleted",
        "d.txt Renamed { from: \"c.txt\" }",
    ];
    changes_become(&running, &all);
    running.git.commit().set_message("The staged".into());
    running.command(SHELVE, Vec::new()).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.failed"), "{told}");
    running.settled();
    assert_eq!(index(), staged);
    changes_become(&running, &all);
    assert_eq!(in_the_stash(&running), 0);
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
    assert_eq!(in_the_stash(&running), 2, "it stays");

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
    assert_eq!(in_the_stash(&running), 2);
    fixture.git(&root, &["reset", "-q", "--hard"]);
    running.settled();

    running.command(UNSHELVE_AND_DROP, element(&first)).unwrap();
    assert!(
        running
            .the_told()
            .starts_with("git.stash-popped: Applied and dropped stash@{0}: On main: First")
    );
    assert_eq!(in_the_stash(&running), 1);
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
    assert_eq!(in_the_stash(&running), 0);
}

fn read(path: &std::path::Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// The names of the entries with what became of them.
fn states(running: &Running) -> Vec<String> {
    let entries = entries(running).into_iter();
    let states = entries.map(|entry| format!("{} {:?}", entry.message, entry.state));
    states.collect()
}

/// An entry with every kind of a change, made by a terminal: a changed file, a new name, a deleted file, an added one and
/// an untracked one.
fn of_every_kind(fixture: &Fixture, name: &str) -> (std::path::PathBuf, Running) {
    let root = fixture.repository(name);
    let long = "1\n2\n3\n4\n5\n6\n7\n8\n";
    fixture.commit(&root, "old.txt", long, "old");
    fixture.commit(&root, "gone.txt", "gone\n", "gone");
    write(&root.join("a.txt"), "one\nTWO\nthree\n");
    fixture.git(&root, &["mv", "old.txt", "new.txt"]);
    fixture.git(&root, &["rm", "-q", "gone.txt"]);
    write(&root.join("added.txt"), "added\n");
    fixture.git(&root, &["add", "added.txt"]);
    write(&root.join("dir/untracked.txt"), "untracked\n");
    fixture.git(&root, &["stash", "push", "-q", "-u", "-m", "Every kind"]);
    let running = start_in(fixture, &root, Start::default());
    running.settled();
    (root, running)
}

/// GT-59: Unshelve of a file brings that file alone back, whatever its change is, and the entry stays as it was.
#[test]
fn g41_gt59_one_file_comes_back() {
    let fixture = Fixture::new();
    let (root, running) = of_every_kind(&fixture, "one-file");
    let listed = shelf(&running);
    let id = entries(&running)[0].id.clone();
    let unshelve = |path: &str| {
        let row = shelf::file_row(&id, path);
        running.command(UNSHELVE, element(&row)).unwrap();
        assert_eq!(
            running.the_told(),
            format!("git.unshelved-file: Unshelved {path} from Every kind")
        );
        let status = fixture.git(&root, &["status", "--porcelain", "-uall"]);
        fixture.git(&root, &["reset", "-q", "--hard"]);
        fixture.git(&root, &["clean", "-q", "-f", "-d"]);
        running.settled();
        status
    };
    assert_eq!(unshelve("a.txt"), "M a.txt");
    assert_eq!(unshelve("gone.txt"), "D gone.txt");
    assert_eq!(unshelve("dir/untracked.txt"), "?? dir/untracked.txt");
    let added = unshelve("added.txt");
    assert!(
        added.ends_with(" added.txt") && !added.contains('\n'),
        "{added}"
    );
    let renamed = unshelve("new.txt");
    assert!(
        renamed.contains("old.txt") && renamed.contains("new.txt"),
        "{renamed}"
    );
    assert!(!renamed.contains("a.txt"), "{renamed}");
    assert_eq!(shelf(&running), listed);
    assert_eq!(states(&running), ["Every kind Shelved"]);
}

/// GT-59: Unshelve and Drop of a file takes it out of its entry, which keeps its name and its time; the last file takes the
/// entry with it. A conflict leaves the entry whole.
#[test]
fn g41_gt59_a_file_is_taken_out_of_its_entry() {
    let fixture = Fixture::new();
    let root = fixture.repository("taken-out");
    fixture.commit(&root, "b.txt", "b\n", "b");
    write(&root.join("a.txt"), "one\nTWO\nthree\n");
    write(&root.join("b.txt"), "B\n");
    write(&root.join("n.txt"), "new\n");
    fixture.git(&root, &["stash", "push", "-q", "-u", "-m", "Three"]);
    let running = start_in(&fixture, &root, Start::default());
    running.settled();
    let first = entries(&running)[0].clone();
    let take_out = |path: &str| {
        let row = shelf::file_row(&entries(&running)[0].id, path);
        running.command(UNSHELVE_AND_DROP, element(&row)).unwrap();
        running.the_told()
    };
    let told = take_out("b.txt");
    assert!(told.starts_with("git.unshelved-file-taken-out: "), "{told}");
    assert_eq!(read(&root.join("b.txt")), "B\n");
    assert_eq!(
        shelf(&running)[0],
        "Three on main: a.txt Modified, n.txt Untracked"
    );
    assert_eq!(entries(&running)[0].time, first.time);

    write(&root.join("a.txt"), "one\nother\nthree\n");
    fixture.git(&root, &["commit", "-q", "-am", "other"]);
    running.settled();
    let told = take_out("a.txt");
    assert!(told.starts_with("git.stash-conflict-kept: "), "{told}");
    assert_eq!(
        shelf(&running)[0],
        "Three on main: a.txt Modified, n.txt Untracked"
    );
    fixture.git(&root, &["reset", "-q", "--hard"]);
    running.settled();
    take_out("n.txt");
    assert_eq!(read(&root.join("n.txt")), "new\n");
    assert_eq!(shelf(&running)[0], "Three on main: a.txt Modified");
    fixture.git(&root, &["reset", "-q", "--hard", "HEAD~1"]);
    running.settled();
    take_out("a.txt");
    assert_eq!(read(&root.join("a.txt")), "one\nTWO\nthree\n");
    assert_eq!(fixture.git(&root, &["stash", "list"]), "");
}

/// GT-61: Save to Shelf keeps a copy of the checked files and leaves the files and the index as they are; the name is the
/// first line of the message, or the field asks for it.
#[test]
fn g41_gt61_a_copy_of_the_changes() {
    let fixture = Fixture::new();
    let root = fixture.repository("copy");
    fixture.commit(&root, "b.txt", "b\n", "b");
    write(&root.join("a.txt"), "one\nTWO\nthree\n");
    write(&root.join("b.txt"), "B\n");
    fixture.git(&root, &["add", "b.txt"]);
    write(&root.join("n.txt"), "new\n");
    let running = start_in(&fixture, &root, Start::default());
    let all = ["a.txt Modified", "b.txt Modified", "n.txt Untracked"];
    changes_become(&running, &all);
    let before = fixture.git(&root, &["status", "--porcelain"]);
    let commit = running.git.commit();
    commit.toggle("file:b.txt");
    commit.toggle("file:n.txt");
    commit.set_message("Half of it\n\nand why".into());
    running.command(commands::SAVE, Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.saved-to-shelf: Saved a copy of 2 files as Half of it"
    );
    assert_eq!(
        shelf(&running),
        ["Half of it on main: a.txt Modified, n.txt Untracked"]
    );
    assert_eq!(fixture.git(&root, &["status", "--porcelain"]), before);

    commit.set_message(String::new());
    commit.toggle("file:n.txt");
    running.host.take_log();
    running.command(commands::SAVE, Vec::new()).unwrap();
    let asked = running.host.take_log();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].starts_with("ask-text git.saved-name"), "{asked:?}");
    let answer = [("text", " "), ("tracked", "a.txt"), ("untracked", "")];
    let answer = answer.map(|(name, value)| Argument::new(name, value));
    running.command(commands::SAVE_AS, answer.to_vec()).unwrap();
    assert!(running.the_told().starts_with("git.saved-to-shelf: "));
    let names = shelf(&running);
    assert!(
        names[0].starts_with("WIP: ") && names[0].ends_with(" b on main: a.txt Modified"),
        "{names:?}"
    );
    commit.set_all(false);
    running.command(commands::SAVE, Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.nothing-to-save: "));
    // The copy is an entry as any other.
    fixture.git(&root, &["reset", "-q", "--hard"]);
    fixture.git(&root, &["clean", "-q", "-f"]);
    running.settled();
    let id = entries(&running)[1].id.clone();
    running.command(UNSHELVE, element(&id)).unwrap();
    assert_eq!(read(&root.join("a.txt")), "one\nTWO\nthree\n");
    assert_eq!(read(&root.join("n.txt")), "new\n");
    assert_eq!(read(&root.join("b.txt")), "b\n");
}

/// GT-62: another name leaves an entry in its place, with its time and its changes; an entry that came back is marked; a
/// dropped one is among the deleted ones and can be restored, unless git threw it away.
#[test]
fn g41_gt62_rename_the_marks_and_restore() {
    let fixture = Fixture::new();
    let root = fixture.repository("names");
    let shelve = |text: &str, name: &str, time: &str| {
        write(&root.join("a.txt"), text);
        let date = format!("GIT_COMMITTER_DATE={time}");
        let run = [date.as_str(), "git", "stash", "push", "-q", "-m", name];
        let ran = std::process::Command::new("env")
            .args(run)
            .current_dir(&root)
            .envs(fixture.environment())
            .status();
        assert!(ran.unwrap().success());
    };
    shelve("one\n", "Older", "@1700000000 +0000");
    shelve("two\n", "Newer", "@1700000100 +0000");
    let running = start_in(&fixture, &root, Start::default());
    running.settled();
    assert_eq!(states(&running), ["Newer Shelved", "Older Shelved"]);
    let [newer, older] = [0, 1].map(|at| entries(&running)[at].id.clone());

    running.host.take_log();
    running.command(commands::RENAME, element(&older)).unwrap();
    let asked = running.host.take_log();
    assert!(
        asked[0].starts_with("ask-text git.shelved-name \"Older\""),
        "{asked:?}"
    );
    let rename = |id: &str, name: &str| {
        let answer = vec![Argument::new("text", name), Argument::new("stash", id)];
        running.command(commands::RENAME_TO, answer).unwrap();
    };
    rename(&older, "The first: one");
    let names = ["Newer Shelved", "The first: one Shelved"];
    assert_eq!(states(&running), names);
    let renamed = entries(&running)[1].clone();
    assert_eq!(
        (renamed.id.as_str(), renamed.time),
        (older.as_str(), 1_700_000_000)
    );
    assert_eq!(renamed.branch.as_deref(), Some("main"));
    rename(&older, "  ");
    assert_eq!(states(&running), names, "an empty name changes nothing");

    running.command(UNSHELVE, element(&older)).unwrap();
    let _ = running.the_told();
    let marked = ["Newer Shelved", "The first: one Unshelved"];
    assert_eq!(states(&running), marked);
    rename(&older, "First");
    assert_eq!(states(&running), ["Newer Shelved", "First Unshelved"]);

    let drop = |id: &str| {
        let confirmed = vec![Argument::new("stash", id)];
        running.confirmed(stash::CONFIRM_DROP, confirmed).unwrap();
        let _ = running.the_told();
    };
    drop(&newer);
    drop(&older);
    assert_eq!(states(&running), ["First Deleted", "Newer Deleted"]);
    assert_eq!(fixture.git(&root, &["stash", "list"]), "");
    let restore = |id: &str| {
        running.command(commands::RESTORE, element(id)).unwrap();
        running.the_told()
    };
    assert_eq!(restore(&newer), "git.restored-shelved: Restored Newer");
    assert_eq!(states(&running), ["Newer Shelved", "First Deleted"]);
    assert_eq!(entries(&running)[0].time, 1_700_000_100);

    fixture.git(
        &root,
        &["reflog", "expire", "--expire-unreachable=now", "--all"],
    );
    fixture.git(&root, &["gc", "-q", "--prune=now"]);
    let left = states(&running);
    assert!(!left.contains(&"First Deleted".to_owned()), "{left:?}");
    assert!(restore(&older).starts_with("git.shelved-is-gone: "));
}

/// GT-62, GT-64: what came back already, and all of it, is dropped after a question that names the entries.
#[test]
fn g41_gt64_many_entries_are_dropped_after_a_question() {
    let fixture = Fixture::new();
    let root = fixture.repository("clear");
    for name in ["One", "Two", "Three"] {
        write(&root.join("a.txt"), name);
        fixture.git(&root, &["stash", "push", "-q", "-m", name]);
    }
    let running = start_in(&fixture, &root, Start::default());
    running.settled();
    let ids: Vec<String> = entries(&running)
        .into_iter()
        .map(|entry| entry.id)
        .collect();
    running
        .command(commands::DROP_UNSHELVED, Vec::new())
        .unwrap();
    assert!(running.the_told().starts_with("git.no-unshelved: "));
    running.command(UNSHELVE, element(&ids[1])).unwrap();
    let _ = running.the_told();
    running.host.take_log();
    running
        .command(commands::DROP_UNSHELVED, Vec::new())
        .unwrap();
    let asked = running.host.take_log();
    assert_eq!(asked.len(), 1);
    assert!(
        asked[0].starts_with("confirm git.confirm-drop-unshelved")
            && asked[0].contains("On main: Two")
            && asked[0].ends_with(&format!("stashes={}", ids[1])),
        "{asked:?}"
    );
    running.command(commands::CLEAR, Vec::new()).unwrap();
    let asked = running.host.take_log();
    assert!(asked[0].contains(&ids.join("\n")), "{asked:?}");
    let all = vec![Argument::new("stashes", ids.join("\n"))];
    running.confirmed(commands::CONFIRM_CLEAR, all).unwrap();
    assert_eq!(running.the_told(), "git.stashes-dropped: Dropped 3 stashes");
    assert_eq!(fixture.git(&root, &["stash", "list"]), "");
    assert_eq!(states(&running).len(), 3, "all of them can be restored");
}

/// GT-64: a branch where the entry was made has its changes, and the entry is dropped; what was staged is staged again.
#[test]
fn g41_gt64_a_branch_and_the_index() {
    let fixture = Fixture::new();
    let root = fixture.repository("branch");
    write(&root.join("a.txt"), "one\nTWO\nthree\n");
    fixture.git(&root, &["stash", "push", "-q", "-m", "For a branch"]);
    write(&root.join("a.txt"), "another\n");
    fixture.git(&root, &["commit", "-q", "-am", "another"]);
    let running = start_in(&fixture, &root, Start::default());
    running.settled();
    let id = entries(&running)[0].id.clone();
    let answer = vec![Argument::new("text", "topic"), Argument::new("stash", id)];
    running.command(commands::BRANCH_TO, answer).unwrap();
    assert_eq!(
        running.the_told(),
        "git.branched-from-stash: Made the branch topic with the changes of For a branch"
    );
    assert_eq!(fixture.git(&root, &["branch", "--show-current"]), "topic");
    assert_eq!(read(&root.join("a.txt")), "one\nTWO\nthree\n");
    assert_eq!(fixture.git(&root, &["stash", "list"]), "");

    fixture.git(&root, &["add", "a.txt"]);
    fixture.git(&root, &["stash", "push", "-q", "-m", "Staged"]);
    running.settled();
    let id = entries(&running)[0].id.clone();
    running.command(commands::WITH_INDEX, element(&id)).unwrap();
    assert!(running.the_told().starts_with("git.stash-applied: "));
    let staged = fixture.git(&root, &["diff", "--cached", "--name-only"]);
    assert_eq!(staged, "a.txt");
    assert_eq!(states(&running)[0], "Staged Unshelved");
}

/// GT-63: Stash Changes… takes the new files too, or leaves in the files what is staged; Stash Silently asks nothing.
#[test]
fn g41_gt63_the_options_of_a_stash() {
    let fixture = Fixture::new();
    let root = fixture.repository("options");
    write(&root.join("n.txt"), "new\n");
    let running = start_in(&fixture, &root, Start::default());
    running.settled();
    running.host.take_log();
    running
        .command(commands::STASH_UNTRACKED, Vec::new())
        .unwrap();
    let asked = running.host.take_log();
    assert!(
        asked[0].starts_with("ask-text git.stash-message"),
        "{asked:?}"
    );
    let answer = [("text", "With new"), ("untracked", "true")];
    let answer = answer.map(|(name, value)| Argument::new(name, value));
    running.command(stash::CREATE, answer.to_vec()).unwrap();
    let _ = running.the_told();
    assert_eq!(shelf(&running), ["With new on main: n.txt Untracked"]);
    assert!(!root.join("n.txt").exists());

    write(&root.join("a.txt"), "staged\n");
    fixture.git(&root, &["add", "a.txt"]);
    running.settled();
    let answer = [("text", "Kept"), ("keep-index", "true")];
    let answer = answer.map(|(name, value)| Argument::new(name, value));
    running.command(stash::CREATE, answer.to_vec()).unwrap();
    let _ = running.the_told();
    assert_eq!(read(&root.join("a.txt")), "staged\n");
    assert_eq!(entries(&running).len(), 2);
    running.host.take_log();
    running
        .command(commands::STASH_SILENTLY, Vec::new())
        .unwrap();
    assert!(running.host.take_log().is_empty(), "nobody is asked");
    let _ = running.the_told();
    assert_eq!(read(&root.join("a.txt")), "one\ntwo\nthree\n");
    assert_eq!(entries(&running).len(), 3);
}

/// GT-65: a shelved file against the file of the project as it is now.
#[test]
fn g41_gt65_a_shelved_file_is_compared_with_the_local_one() {
    let fixture = Fixture::new();
    let (root, running) = of_every_kind(&fixture, "compare");
    drop(running);
    let from_the_disk = Start {
        disk_documents: true,
        ..Start::default()
    };
    let running = start_in(&fixture, &root, from_the_disk);
    running.settled();
    let id = entries(&running)[0].id.clone();
    running.host.take_log();
    running.command(commands::COMPARE, element(&id)).unwrap();
    assert!(
        running
            .the_told()
            .starts_with("git.no-shelved-file-selected: ")
    );
    let row = shelf::file_row(&id, "a.txt");
    running.command(commands::COMPARE, element(&row)).unwrap();
    let log = running.host.take_log();
    let key = format!("{id} WORKING a.txt");
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(
        log[0].starts_with("open-view git.diff ") && log[0].contains(&key),
        "{log:?}"
    );
    let sides = diff::source(&running.git).read(&DiffKey::decode(&key).unwrap());
    let sides = wait(sides).unwrap();
    let difference = Difference::new(sides.old, sides.new);
    let lines = |old| -> Vec<Vec<u8>> {
        let lines = difference.lines(old, 0..3).into_iter();
        lines.map(<[u8]>::to_vec).collect()
    };
    assert_eq!(lines(true)[1], b"TWO\n");
    assert_eq!(lines(false)[1], b"two\n");
}
