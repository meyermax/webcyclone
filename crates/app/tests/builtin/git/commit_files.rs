//! What is done with a file of a commit of the log (G14, docs/decisions/0197), on real repositories: the differences and
//! the version that open, and the file that comes back into the working tree.

use std::path::Path;

use webcyclone_builtin_git::{
    diff::{self, Content, DiffKey, Side},
    history::file::{COMPARE_BEFORE, COMPARE_WITH_LOCAL, CONFIRM_GET, GET, OPEN_REVISION},
    log::{self, ObjectId, several::combined},
};
use webcyclone_core::{api::commands::Argument, testing::wait};

use super::{
    branching::start_in,
    history::{asked, id, three},
    support::{Fixture, Running, Start, start, write},
};

/// Runs a command with the file `path` of the commit, as the window does.
fn run(running: &Running, command: &str, commit: &str, path: &str) {
    let source = log::source(&running.git);
    let commit = ObjectId::from_hex(commit.as_bytes()).unwrap();
    let files = combined(&[wait(source.details(commit)).unwrap()]);
    let file = files.iter().find(|combined| combined.file.path == path);
    let file = file.unwrap_or_else(|| panic!("no {path} in the commit"));
    wait(source.run_on_file(command, file));
}

fn read(root: &Path, path: &str) -> String {
    std::fs::read_to_string(root.join(path)).unwrap()
}

/// G14, GT-111, GT-112: a file of a commit opens against the working file, the one before the commit too, by its name then;
/// and alone, as it was. A project that is not trusted may look as well.
#[test]
fn g14_gt111_gt112_the_tabs_of_a_file_of_a_commit() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    fixture.git(&root, &["mv", "a.txt", "d.txt"]);
    fixture.commit(&root, "b.txt", "changed\n", "fourth");
    let last = id(&fixture, &root, "HEAD");
    let running = start_in(
        &fixture,
        &root,
        Start {
            trusted: false,
            ..Start::default()
        },
    );
    let opened = |command: &str, path: &str| {
        run(&running, command, &last, path);
        asked(&running)
    };
    let tab = |key: &str| vec![format!("open-view git.diff {key} with focus")];
    let expected = tab(&format!("{last} WORKING b.txt"));
    assert_eq!(opened(COMPARE_WITH_LOCAL, "b.txt"), expected);
    let expected = tab(&format!("{last}^ WORKING b.txt"));
    assert_eq!(opened(COMPARE_BEFORE, "b.txt"), expected);
    let expected = tab(&format!("{last}^ WORKING d.txt a.txt"));
    assert_eq!(opened(COMPARE_BEFORE, "d.txt"), expected);
    let expected = tab(&format!("{last} {last} b.txt"));
    assert_eq!(opened(OPEN_REVISION, "b.txt"), expected);

    // The sides of these tabs, and the lists they go through.
    let source = diff::source(&running.git);
    let text = |side: &Side| match &side.content {
        Content::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        other => format!("{other:?}"),
    };
    let sides = wait(source.read(&DiffKey::before_against_working(&last, "b.txt", None)));
    assert_eq!(text(&sides.unwrap().old), "b\n");
    let one = DiffKey::at(&id(&fixture, &root, "HEAD~1"), "b.txt");
    let sides = wait(source.read(&one)).unwrap();
    assert_eq!([text(&sides.old), text(&sides.new)], ["b\n", "b\n"]);
    assert_eq!(wait(source.files(&one)), None);
}

/// G14: a project that is a folder of the repository has no working file outside of it: the person is told.
#[test]
fn g14_gt111_a_file_outside_of_the_project() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    fixture.commit(&root, "sub/e.txt", "e\n", "fourth");
    let second = id(&fixture, &root, "HEAD~2");
    let running = start(&root.join("sub"), Start::default());
    running.git.queue().set_environment(fixture.environment());
    running.settled();
    run(&running, COMPARE_WITH_LOCAL, &second, "b.txt");
    let told = "git.file-outside: b.txt is outside of the project";
    assert_eq!(running.the_told(), told);
    assert!(asked(&running).is_empty());
}

/// G14, GT-113: a file of a commit comes back into the working tree and not into the index. It is asked about only when the
/// working file has something that git does not have.
#[test]
fn g14_gt113_a_file_comes_back_from_a_commit() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let second = id(&fixture, &root, "HEAD~1");
    fixture.commit(&root, "b.txt", "changed\n", "fourth");
    let running = start_in(&fixture, &root, Start::default());
    let status = || fixture.git(&root, &["status", "--porcelain"]);
    let get = || {
        run(&running, GET, &second, "b.txt");
        running.operated();
    };
    get();
    assert_eq!(read(&root, "b.txt"), "b\n");
    assert_eq!(status(), "M b.txt", "the index has the last version");
    let done = format!("git.got-file: b.txt is as it was in {}", &second[..8]);
    assert_eq!(running.the_told(), done);
    assert!(asked(&running).is_empty(), "nothing was lost");

    // A change that git has not.
    write(&root.join("b.txt"), "mine\n");
    get();
    let short = &second[..8];
    let question = format!(
        "confirm git.confirm-get-file path=b.txt commit={short} -> git.get-file-confirmed commit={second} path=b.txt"
    );
    assert_eq!(asked(&running), [question]);
    assert_eq!(read(&root, "b.txt"), "mine\n", "not before the answer");
    let answer = [("commit", second.as_str()), ("path", "b.txt")];
    let answer = answer.map(|(name, it)| Argument::new(name, it));
    running.confirmed(CONFIRM_GET, answer.to_vec()).unwrap();
    assert_eq!(read(&root, "b.txt"), "b\n");
    assert_eq!(running.the_told(), done);

    // A file that is gone, and one that git does not know in its place.
    fixture.git(&root, &["rm", "-q", "--force", "b.txt"]);
    get();
    assert_eq!(read(&root, "b.txt"), "b\n");
    assert_eq!(status(), "D  b.txt\n?? b.txt");
    running.told();
    get();
    assert_eq!(asked(&running).len(), 1, "an untracked file is lost");
}

/// G14, GT-113: what the editor has and the disk has not is written before git is asked what is lost: the question knows of
/// it, and Cancel leaves it in the file.
#[test]
fn g14_gt113_the_open_document_is_saved_before_the_question() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let second = id(&fixture, &root, "HEAD~1");
    write(&root.join("b.txt"), "mine\n");
    let running = start_in(&fixture, &root, Start::default());
    let documents = &running.host.documents;
    for path in ["b.txt", "c.txt"] {
        documents.add_file(path, "mine\n");
        documents.open(path);
        documents.type_after(path, "mine", " too");
    }
    run(&running, GET, &second, "b.txt");
    assert_eq!(asked(&running).len(), 1);
    assert_eq!(documents.file("b.txt").as_deref(), Some("mine too\n"));
    assert_eq!(
        documents.file("c.txt").as_deref(),
        Some("mine\n"),
        "another"
    );
}

/// SEC-2, G14: a project that is not trusted is not written, and is not asked about it.
#[test]
fn g14_sec2_an_untrusted_project_gets_no_file() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let second = id(&fixture, &root, "HEAD~1");
    write(&root.join("b.txt"), "mine\n");
    let how = Start {
        trusted: false,
        ..Start::default()
    };
    let running = start_in(&fixture, &root, how);
    run(&running, GET, &second, "b.txt");
    assert!(asked(&running).is_empty());
    assert_eq!(read(&root, "b.txt"), "mine\n");
    assert_eq!(running.told().len(), 1);
}
