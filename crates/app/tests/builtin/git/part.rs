//! Some files of a commit and the files of a merge (G43, docs/decisions/0197), on real repositories.

use std::path::Path;

use webcyclone_builtin_git::{
    history::{
        part::{REVERT_FILES, TAKE_FILES},
        show::SHOW_REPOSITORY,
    },
    log::{self, Combined, Details, ObjectId, several::combined},
};
use webcyclone_core::testing::wait;

use super::{
    branching::start_in,
    history::{asked, element, id, three},
    support::{Fixture, Running, Start, write},
};

fn details(running: &Running, commit: &str) -> Details {
    let commit = ObjectId::from_hex(commit.as_bytes()).unwrap();
    wait(log::source(&running.git).details(commit)).unwrap()
}

/// Runs a command with the files `paths` of the commit, as the window does; what the person is told.
fn change(running: &Running, command: &str, commit: &str, paths: &[&str]) -> String {
    let files = combined(&[details(running, commit)]).into_iter();
    let files = files.filter(|combined| paths.contains(&combined.file.path.as_str()));
    let files: Vec<Combined> = files.collect();
    assert_eq!(files.len(), paths.len());
    wait(log::source(&running.git).change_files(command, &files));
    running.operated();
    running.the_told()
}

fn read(root: &Path, path: &str) -> Option<String> {
    std::fs::read_to_string(root.join(path)).ok()
}

/// G43, GT-114: what a commit did to the chosen files is taken back in the working tree and done there again, the names and
/// the bytes too; the other files, the index and the commits stay.
#[test]
fn g43_gt114_the_changes_of_some_files() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    fixture.git(&root, &["mv", "c.txt", "moved.txt"]);
    std::fs::write(root.join("bytes"), [0_u8, 159, 146, 150]).unwrap();
    write(&root.join("b.txt"), "changed\n");
    fixture.git(&root, &["add", "-A"]);
    fixture.git(&root, &["commit", "-q", "-m", "fourth"]);
    let last = id(&fixture, &root, "HEAD");
    let running = start_in(&fixture, &root, Start::default());
    let told = |what: &str, count: usize| {
        let short = &last[..8];
        let (id, words) = match what {
            TAKE_FILES => ("git.changes-taken", "are in the working tree"),
            _ => ("git.changes-reverted", "are taken back in the working tree"),
        };
        format!("{id}: The changes of {short} {words}. Files: {count}")
    };
    let both = ["moved.txt", "bytes"];
    assert_eq!(
        change(&running, REVERT_FILES, &last, &both),
        told(REVERT_FILES, 2)
    );
    assert_eq!(read(&root, "c.txt").as_deref(), Some("c\n"));
    assert!(!root.join("moved.txt").exists() && !root.join("bytes").exists());
    assert_eq!(
        read(&root, "b.txt").as_deref(),
        Some("changed\n"),
        "not chosen"
    );
    assert_eq!(fixture.git(&root, &["diff", "--cached", "--name-only"]), "");
    assert_eq!(id(&fixture, &root, "HEAD"), last);
    assert_eq!(
        change(&running, TAKE_FILES, &last, &both),
        told(TAKE_FILES, 2)
    );
    assert_eq!(fixture.git(&root, &["status", "--porcelain"]), "");
    assert_eq!(
        std::fs::read(root.join("bytes")).unwrap(),
        [0, 159, 146, 150]
    );
    // The first commit has no parent.
    let first = id(&fixture, &root, "HEAD~3");
    change(&running, REVERT_FILES, &first, &["a.txt"]);
    assert!(!root.join("a.txt").exists());
}

/// G43, GT-114: changes that do not fit the files change none of them, and the person is told why; so are changes of
/// several commits at once.
#[test]
fn g43_gt114_changes_that_do_not_fit() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    write(&root.join("a.txt"), "one\nTWO\nthree\n");
    write(&root.join("b.txt"), "changed\n");
    fixture.git(&root, &["commit", "-q", "-am", "fourth"]);
    write(&root.join("b.txt"), "mine\n");
    let last = id(&fixture, &root, "HEAD");
    let running = start_in(&fixture, &root, Start::default());
    let told = change(&running, REVERT_FILES, &last, &["a.txt", "b.txt"]);
    let expected = format!(
        "git.changes-do-not-apply: The changes of {} do not fit the files as they are now, so nothing was changed: ",
        &last[..8]
    );
    assert!(
        told.starts_with(&expected) && told.contains("b.txt"),
        "{told}"
    );
    assert_eq!(read(&root, "a.txt").as_deref(), Some("one\nTWO\nthree\n"));
    assert_eq!(read(&root, "b.txt").as_deref(), Some("mine\n"));

    let before = id(&fixture, &root, "HEAD~1");
    let of_both = combined(&[details(&running, &last), details(&running, &before)]);
    wait(log::source(&running.git).change_files(TAKE_FILES, &of_both));
    let told = "git.changes-of-one-commit: Select one commit to take or to revert the changes of its files";
    assert_eq!(running.the_told(), told);
}

/// SEC-2, G43: a project that is not trusted is not written.
#[test]
fn g43_sec2_an_untrusted_project_is_not_changed() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let last = id(&fixture, &root, "HEAD");
    let how = Start {
        trusted: false,
        ..Start::default()
    };
    let running = start_in(&fixture, &root, how);
    change(&running, REVERT_FILES, &last, &["c.txt"]);
    assert!(root.join("c.txt").exists());
}

/// G43, GT-110: a merge has its files against each parent, as `git diff` has them, and the ones that no parent has so, as
/// the combined difference of git has them; its changes are taken back against the parent that was chosen.
#[test]
fn g43_gt110_the_files_of_a_merge() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    fixture.git(&root, &["switch", "-q", "-c", "topic", "HEAD~2"]);
    write(&root.join("a.txt"), "one\ntwo\nof topic\n");
    fixture.git(&root, &["commit", "-q", "-am", "of topic"]);
    fixture.commit(&root, "t.txt", "t\n", "a file of topic");
    fixture.git(&root, &["switch", "-q", "main"]);
    write(&root.join("a.txt"), "one\ntwo\nof main\n");
    fixture.git(&root, &["commit", "-q", "-am", "of main"]);
    let merged = fixture.git_output(&root, &["merge", "-q", "--no-commit", "topic"]);
    assert!(!merged.status.success(), "a conflict");
    write(&root.join("a.txt"), "one\ntwo\nof both\n");
    fixture.git(&root, &["add", "a.txt"]);
    fixture.git(&root, &["commit", "-q", "-m", "the merge"]);
    let merge = id(&fixture, &root, "HEAD");
    let running = start_in(&fixture, &root, Start::default());
    let of_the_merge = details(&running, &merge);
    let paths = |files: &[log::ChangedFile]| {
        let paths = files.iter().map(|file| file.path.as_str());
        paths.collect::<Vec<_>>().join("\n")
    };
    let of_git = |parent: &str| fixture.git(&root, &["diff", "--name-only", parent, &merge]);
    let against: Vec<String> = of_the_merge
        .against_parents
        .iter()
        .map(|it| paths(it))
        .collect();
    assert_eq!(against, [of_git("HEAD^1"), of_git("HEAD^2")]);
    assert_eq!(against, ["a.txt\nt.txt", "a.txt\nb.txt\nc.txt"]);
    let arguments = ["diff-tree", "--cc", "--name-only", "--no-commit-id", &merge];
    let combined_by_git = fixture.git(&root, &arguments);
    assert_eq!(paths(&of_the_merge.own_of_the_merge()), combined_by_git);
    assert_eq!(combined_by_git, "a.txt");
    assert!(
        details(&running, &id(&fixture, &root, "HEAD~1"))
            .against_parents
            .is_empty()
    );

    let second = of_the_merge.parents[1];
    let b = of_the_merge.against_parents[1][1].clone();
    let b = Combined::of_one(of_the_merge.id, b, Some(second));
    wait(log::source(&running.git).change_files(REVERT_FILES, &[b]));
    running.operated();
    assert!(!root.join("b.txt").exists(), "topic has no such file");
}

/// G43, GT-88: the files of the project at a commit, a folder at a time: its folders first, then its files, by name. The
/// command asks the window for them, also in a project that is not trusted.
#[test]
fn g43_gt88_the_files_of_the_project_at_a_commit() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    std::fs::create_dir_all(root.join("src/in")).unwrap();
    for path in ["src/in/c.ts", "src/B.ts", "src/a.ts", "Z.md"] {
        write(&root.join(path), "text\n");
    }
    fixture.git(&root, &["add", "-A"]);
    fixture.git(&root, &["commit", "-q", "-m", "folders"]);
    let how = Start {
        trusted: false,
        ..Start::default()
    };
    let running = start_in(&fixture, &root, how);
    let source = log::source(&running.git);
    let files = |commit: &str, folder: &str| {
        let commit = id(&fixture, &root, commit);
        let commit = ObjectId::from_hex(commit.as_bytes()).unwrap();
        let entries = wait(source.files_at(commit, folder)).unwrap().into_iter();
        let entries = entries.map(|(name, is_folder)| if is_folder { name + "/" } else { name });
        entries.collect::<Vec<_>>().join(" ")
    };
    assert_eq!(files("HEAD", ""), "src/ a.txt b.txt c.txt Z.md");
    assert_eq!(files("HEAD", "src"), "in/ a.ts B.ts");
    assert_eq!(files("HEAD", "src/in"), "c.ts");
    assert_eq!(files("HEAD~2", ""), "a.txt b.txt");
    assert_eq!(files("HEAD~2", "src"), "", "it was not there");

    let first = id(&fixture, &root, "HEAD~3");
    let seen = source.state().seen();
    running.command(SHOW_REPOSITORY, element(&first)).unwrap();
    let asked_for = source.state().news(seen).repository_at;
    assert_eq!(asked_for.map(|id| id.to_string()), Some(first));
    assert_eq!(asked(&running), ["show git.log with focus"]);
    running.command(SHOW_REPOSITORY, element("gone")).unwrap();
    assert!(running.the_told().starts_with("git.no-commit-selected: "));
}
