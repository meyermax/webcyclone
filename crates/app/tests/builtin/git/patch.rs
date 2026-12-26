//! Patches (G42, GT-66, GT-67, docs/decisions/0196) on real repositories: what is made of the changes and of a commit, and
//! what a patch does with the files.

use std::path::Path;

use webcyclone_builtin_git::patch;
use webcyclone_core::api::commands::Argument;

use super::{
    commit::{changes_become, start_on, status},
    support::{Fixture, Running, write},
};

fn on_the_clipboard(running: &Running) -> String {
    running.copied.take().unwrap_or_default()
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// The window Commit with the files of a patch.
fn show(running: &Running, text: &str) {
    *running.copied.0.lock().unwrap() = Some(text.to_owned());
    running
        .command(patch::APPLY_FROM_CLIPBOARD, Vec::new())
        .unwrap();
    assert!(running.git.commit().lock().patch.is_some(), "it is shown");
}

/// Applies what is shown and says what was told.
fn apply(running: &Running) -> String {
    running.command(patch::APPLY_CHOSEN, Vec::new()).unwrap();
    assert!(running.git.commit().lock().patch.is_none());
    running.the_told()
}

/// A repository with a changed file, a deleted one and a new one that git does not know.
fn changed(fixture: &Fixture, name: &str) -> (std::path::PathBuf, Running) {
    let root = fixture.repository(name);
    fixture.commit(&root, "gone.txt", "gone\n", "gone");
    write(&root.join("a.txt"), "one\nTWO\nthree\n");
    std::fs::remove_file(root.join("gone.txt")).unwrap();
    write(&root.join("dir/new.txt"), "new\n");
    let running = start_on(fixture, &root);
    let changes = [
        "a.txt Modified",
        "dir/new.txt Untracked",
        "gone.txt Deleted",
    ];
    changes_become(&running, &changes);
    (root, running)
}

/// GT-66, GT-67: the patch of the changes has the new and the deleted files too, and leaves the index as it is; applied to the
/// files as they were it makes the same changes, and taken back it leaves none.
#[test]
fn g42_the_changes_go_there_and_back() {
    let fixture = Fixture::new();
    let (root, running) = changed(&fixture, "there");
    let before = status(&fixture, &root);
    let paths = ["a.txt", "dir/new.txt", "gone.txt"].map(str::to_owned);
    let elements = Argument::new("elements", paths.to_vec());
    running
        .command("git.copy-patch-of-file", vec![elements])
        .unwrap();
    assert!(running.the_told().starts_with("git.patch-copied: "));
    let patch = on_the_clipboard(&running);
    for part in ["-two\n+TWO\n", "+++ b/dir/new.txt", "deleted file mode"] {
        assert!(patch.contains(part), "{part:?} in {patch}");
    }
    assert_eq!(status(&fixture, &root), before);

    fixture.git(&root, &["reset", "-q", "--hard"]);
    fixture.git(&root, &["clean", "-q", "-f", "-d"]);
    running.settled();
    show(&running, &patch);
    assert_eq!(
        apply(&running),
        "git.patch-applied: Applied the patch: files changed: 3"
    );
    assert_eq!(status(&fixture, &root), before);
    assert_eq!(read(&root.join("a.txt")), "one\nTWO\nthree\n");

    show(&running, &patch);
    let commit = running.git.commit();
    commit.change_the_patch(|applying| applying.toggle_reversed());
    let _ = apply(&running);
    assert!(status(&fixture, &root).is_empty());
}

/// GT-66: the selected row of the window Commit goes into a file whose name is asked for; one that is there already is not
/// written over, and the file of a patch is called one.
#[test]
fn g42_gt66_a_patch_is_written_into_a_file() {
    let fixture = Fixture::new();
    let (root, running) = changed(&fixture, "file");
    let root_name = root.canonicalize().unwrap().display().to_string();
    running.git.commit().set_cursor(Some("file:a.txt".into()));
    running.host.take_log();
    running.command(patch::CREATE, Vec::new()).unwrap();
    let asked = running.host.take_log();
    let expected = format!("ask-text git.patch-name \"{root_name}/a.txt.patch\"");
    assert_eq!(asked, [expected]);
    let answer = |file: &str| {
        let args = vec![Argument::new("text", file), Argument::new("paths", "a.txt")];
        running.command(patch::CREATE_AS, args).unwrap();
    };
    answer("a.txt");
    let told = running.the_told();
    assert_eq!(
        told,
        format!("git.patch-created: Created the patch {root_name}/a.txt.patch")
    );
    let written = read(&root.join("a.txt.patch"));
    assert!(written.contains("+TWO") && !written.contains("new.txt"));
    running.host.take_log();
    answer("a.txt.patch");
    let asked = running.host.take_log();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].ends_with("error patch.is-there"), "{asked:?}");
    assert_eq!(read(&root.join("a.txt.patch")), written);
}

/// GT-66: the patch of a commit has its message; a merge has none.
#[test]
fn g42_gt66_the_patch_of_a_commit() {
    let fixture = Fixture::new();
    let root = fixture.repository("of-commit");
    write(&root.join("a.txt"), "changed\n");
    fixture.git(&root, &["commit", "-q", "-am", "Change it\n\nand why"]);
    let running = start_on(&fixture, &root);
    running.settled();
    let head = fixture.git(&root, &["rev-parse", "HEAD"]);
    let of = |id: &str| vec![Argument::new("element", id)];
    running.command(patch::COPY_OF_COMMIT, of(&head)).unwrap();
    assert!(running.the_told().starts_with("git.patch-copied: "));
    let patch = on_the_clipboard(&running);
    assert!(patch.contains("Subject: [PATCH] Change it") && patch.contains("and why"));
    assert!(patch.contains("+changed"));

    fixture.git(&root, &["switch", "-q", "-c", "topic", "HEAD~1"]);
    fixture.commit(&root, "b.txt", "b\n", "b");
    fixture.git(&root, &["merge", "-q", "--no-edit", "main"]);
    running.settled();
    let merge = fixture.git(&root, &["rev-parse", "HEAD"]);
    running.command(patch::COPY_OF_COMMIT, of(&merge)).unwrap();
    assert!(running.the_told().starts_with("git.patch-empty: "));
    running.command(patch::COPY_OF_COMMIT, Vec::new()).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.no-commit-selected: "), "{told}");
}

/// GT-67: only the files with a flag are changed, and the names of a patch made higher up lose the directories before the ones
/// of the repository.
#[test]
fn g42_gt67_some_files_of_a_patch_made_elsewhere() {
    let fixture = Fixture::new();
    let root = fixture.repository("elsewhere");
    fixture.commit(&root, "b.txt", "b\n", "b");
    let running = start_on(&fixture, &root);
    running.settled();
    let patch = "\
--- old/project/a.txt\t2026-01-01 10:00:00
+++ new/project/a.txt\t2026-01-02 10:00:00
@@ -1,3 +1,3 @@
 one
-two
+TWO
 three
--- old/project/b.txt
+++ new/project/b.txt
@@ -1 +1 @@
-b
+B
";
    show(&running, patch);
    let commit = running.git.commit();
    assert_eq!(commit.lock().patch.as_ref().unwrap().strip(), 2);
    commit.change_the_patch(|applying| applying.toggle(1));
    let told = apply(&running);
    assert!(told.ends_with("files changed: 1"), "{told}");
    assert_eq!(status(&fixture, &root), [" M a.txt"]);

    *running.copied.0.lock().unwrap() = Some("only words".into());
    running
        .command(patch::APPLY_FROM_CLIPBOARD, Vec::new())
        .unwrap();
    assert!(running.the_told().starts_with("git.not-a-patch: "));
    assert!(commit.lock().patch.is_none());
}

/// GT-67: where the text is another one by now git merges, and says where it could not; nothing is staged by that. A patch of a
/// text that git does not know changes nothing.
#[test]
fn g42_gt67_a_patch_that_does_not_fit_as_it_is() {
    let fixture = Fixture::new();
    let root = fixture.repository("merges");
    let long = |second: &str, last: &str| format!("one\n{second}\n3\n4\n5\n6\n7\n8\n{last}\n");
    fixture.commit(&root, "l.txt", &long("two", "nine"), "long");
    write(&root.join("l.txt"), &long("TWO", "nine"));
    let patch = fixture.git_raw(&root, &["diff", "--full-index"]);
    let commit = |text: &str| {
        write(&root.join("l.txt"), text);
        fixture.git(&root, &["commit", "-q", "-am", "another text"]);
    };
    // The context of the change is another one, and the change itself fits.
    commit(&long("two", "nine").replace("3\n4\n", "THREE\n4\n"));
    let running = start_on(&fixture, &root);
    running.settled();
    show(&running, &patch);
    let told = apply(&running);
    assert!(
        told.starts_with("git.patch-merged: ") || told.starts_with("git.patch-conflict: "),
        "{told}"
    );
    fixture.git(&root, &["reset", "-q", "--hard"]);

    commit(&long("deux", "nine"));
    running.settled();
    show(&running, &patch);
    let told = apply(&running);
    assert!(told.starts_with("git.patch-conflict: "), "{told}");
    assert!(told.contains("l.txt"));
    assert!(read(&root.join("l.txt")).contains("<<<<<<<"));
    fixture.git(&root, &["reset", "-q", "--hard"]);
    running.settled();

    let unknown = "--- a/l.txt\n+++ b/l.txt\n@@ -1 +1 @@\n-nothing like it\n+x\n";
    show(&running, unknown);
    let told = apply(&running);
    assert!(told.starts_with("git.patch-does-not-fit: "), "{told}");
    assert!(status(&fixture, &root).is_empty());
}

/// GT-67: a patch is read from a file by its path, and the field says why one cannot be read; Enter shows what the patch
/// would do and changes nothing.
#[test]
fn g42_gt67_a_patch_from_a_file_and_its_preview() {
    let fixture = Fixture::new();
    let root = fixture.repository("from-file");
    let patch = "--- a/a.txt\n+++ b/a.txt\n@@ -1,3 +1,3 @@\n one\n-two\n+TWO\n three\n";
    write(&root.join("fix.patch"), patch);
    let running = start_on(&fixture, &root);
    running.settled();
    running.host.take_log();
    let from = |file: &str| {
        let args = vec![Argument::new("text", file)];
        running.command(patch::APPLY_FROM, args).unwrap();
    };
    from("none.patch");
    let asked = running.host.take_log();
    assert_eq!(
        asked,
        ["ask-text git.patch-file \"none.patch\" error patch.unreadable"]
    );
    from("fix.patch");
    assert!(running.git.commit().lock().patch.is_some());
    running.host.take_log();
    running.command(patch::PREVIEW, Vec::new()).unwrap();
    let log = running.host.take_log();
    assert!(log[0].starts_with("open-view git.diff "), "{log:?}");
    assert_eq!(read(&root.join("a.txt")), "one\ntwo\nthree\n");
    let key = webcyclone_builtin_git::diff::DiffKey::texts("a.txt", "a.txt.patch");
    let source = webcyclone_builtin_git::diff::source(&running.git);
    let sides = webcyclone_core::testing::wait(source.read(&key)).unwrap();
    let difference = webcyclone_builtin_git::diff::Difference::new(sides.old, sides.new);
    assert_eq!(difference.lines(true, 1..2), [b"two\n"]);
    assert_eq!(difference.lines(false, 1..2), [b"TWO\n"]);
}
