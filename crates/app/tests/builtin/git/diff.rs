//! The sides of the differences (GIT-3, step 5) on real repositories: the working file against HEAD with the
//! text of the open document or of the file, the index and the commits (the keys of steps 6 and 8), new,
//! deleted, renamed, untracked and binary files, CRLF, and the news that HEAD moved. The documents are the
//! ones of the core for the tests (`MemoryDocuments`), the repository is real.

use std::time::{Duration, Instant};

use webcyclone_builtin_git::diff::{self, Content, DiffKey, Problem, Sides};
use webcyclone_core::{
    api::{
        commands::Argument,
        text::{Position, Range, TextEdit},
    },
    testing::wait,
};

use super::support::{Fixture, Running, Start, start, write};

fn read(running: &Running, key: &DiffKey) -> Result<Sides, Problem> {
    wait(diff::source(&running.git).read(key))
}

fn text(content: &Content) -> String {
    match content {
        Content::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        other => format!("{other:?}"),
    }
}

fn label(sides: &Sides) -> (String, String) {
    let argument = |message: &webcyclone_core::api::texts::Message| {
        let arguments = message
            .arguments
            .iter()
            .map(|argument| argument.value.clone());
        format!(
            "{} {}",
            message.key,
            arguments.collect::<Vec<_>>().join(" ")
        )
    };
    (argument(&sides.old.label), argument(&sides.new.label))
}

/// GIT-3, PL-11, AR-3: the language of a side is the one the core gives the name of the file (`documents.language-of`):
/// the language of a plugin too, of the file that is not open, of the open document and of the staged one. The
/// plugin keeps no copy of the table.
#[test]
fn git3_pl11_a_side_is_in_the_language_that_the_core_gives() {
    let fixture = Fixture::new();
    let root = fixture.repository("languages");
    write(&root.join("Cargo.toml"), "[package]\n");
    fixture.git(&root, &["add", "Cargo.toml"]);
    fixture.git(&root, &["commit", "-q", "-m", "toml"]);
    write(&root.join("Cargo.toml"), "[package]\nname = \"a\"\n");
    let running = start(&root, Start::default());
    running.settled();
    let documents = &running.host.documents;
    documents.add_file("Cargo.toml", "[package]\nname = \"a\"\n");
    let language = |key: &DiffKey| read(&running, key).unwrap().language;
    assert_eq!(language(&DiffKey::working("Cargo.toml")), "plaintext");

    let plugin = webcyclone_core::testing::plugin(
        "acme.toml",
        vec![webcyclone_core::testing::language("toml").into()],
    );
    let registry = &running.host.registry;
    registry
        .register(plugin, webcyclone_core::TrustLevel::ThirdParty)
        .unwrap();
    assert_eq!(
        language(&DiffKey::working("Cargo.toml")),
        "toml",
        "not open"
    );
    fixture.git(&root, &["add", "Cargo.toml"]);
    assert_eq!(language(&DiffKey::staged("Cargo.toml")), "toml", "staged");
    documents.open("Cargo.toml");
    assert_eq!(language(&DiffKey::working("Cargo.toml")), "toml", "open");
    assert_eq!(language(&DiffKey::working("a.txt")), "plaintext");
}

/// GIT-3: the working file against HEAD: the file as the core reads it, then the text of its open document
/// with the changes that are not saved and its version; HEAD as it was committed, with its short id.
#[test]
fn git3_the_working_file_against_head() {
    let fixture = Fixture::new();
    let root = fixture.repository("working");
    write(&root.join("a.txt"), "one\nTWO\nthree\n");
    let running = start(&root, Start::default());
    running.settled();
    let documents = &running.host.documents;
    documents.add_file("a.txt", "one\nTWO\nthree\n");
    let head = fixture.git(&root, &["rev-parse", "--short=7", "HEAD"]);

    let sides = read(&running, &DiffKey::working("a.txt")).unwrap();
    assert_eq!(text(&sides.old.content), "one\ntwo\nthree\n");
    assert_eq!(text(&sides.new.content), "one\nTWO\nthree\n");
    assert_eq!(sides.version, None);
    assert_eq!(sides.language, "plaintext");
    assert!(!sides.untracked);
    assert_eq!(
        label(&sides),
        (
            format!("diff.side.head {head}"),
            "diff.side.working ".into()
        )
    );

    let document = documents.open("a.txt");
    let start = Position::new(0, 0);
    documents.edit("a.txt", &[TextEdit::new(Range::at(start), "zero\n")]);
    let sides = read(&running, &DiffKey::working("a.txt")).unwrap();
    assert_eq!(text(&sides.new.content), "zero\none\nTWO\nthree\n");
    assert!(
        sides.version > Some(document.version),
        "{:?}",
        sides.version
    );
}

/// U49, UI-176: two files are read through the documents of the core, a repository is not asked: a file is compared with
/// one that has its text too, one that is not there and `/dev/null` are absent.
#[test]
fn u49_ui176_two_files_need_no_repository() {
    let fixture = Fixture::new();
    let root = fixture.path("no repository");
    std::fs::create_dir_all(&root).unwrap();
    let running = start(&root, Start::default());
    running.settled();
    let documents = &running.host.documents;
    documents.add_file("old.txt", "one\n");
    documents.add_file("new.txt", "two\n");
    let working = read(&running, &DiffKey::working("new.txt"));
    assert_eq!(working.unwrap_err(), Problem::NoRepository);
    let sides = read(&running, &DiffKey::files("old.txt", "new.txt")).unwrap();
    assert_eq!(
        (text(&sides.old.content), text(&sides.new.content)),
        ("one\n".into(), "two\n".into())
    );
    let names = (
        "diff.side.file old.txt".to_owned(),
        "diff.side.file new.txt".to_owned(),
    );
    assert_eq!(label(&sides), names);
    assert!(!sides.untracked);
    documents.open("new.txt");
    let open = read(&running, &DiffKey::files("old.txt", "new.txt")).unwrap();
    assert!(open.version.is_some(), "a revert edits the open document");
    for nothing in ["/dev/null", "gone.txt"] {
        let sides = read(&running, &DiffKey::files("old.txt", nothing)).unwrap();
        assert_eq!(sides.new.content, Content::Absent, "{nothing}");
    }
}

/// U48: a text that came with the command is the old side of a file of the disk or of the editor, or of another text; no
/// repository is asked. A text that is not kept any more says so, and a command without anything to compare with is
/// refused.
#[test]
fn u48_a_text_is_compared_without_a_file_of_its_own() {
    let fixture = Fixture::new();
    let root = fixture.path("no repository");
    std::fs::create_dir_all(&root).unwrap();
    let running = start(&root, Start::default());
    running.settled();
    let documents = &running.host.documents;
    documents.add_file("a.txt", "one\n");
    let command = |arguments: &[(&str, &str)]| {
        let arguments = arguments.iter();
        let arguments = arguments.map(|(name, value)| Argument::new(*name, *value));
        let calls = &running.host.calls;
        wait(calls.run_command("git.compare-text", arguments.collect())?)
    };
    let key = DiffKey::text("On Disk", "a.txt");
    assert_eq!(read(&running, &key), Err(Problem::GoneText));
    let _ = command(&[("text", "zero\n"), ("title", "On Disk"), ("path", "a.txt")]);
    let sides = read(&running, &key).unwrap();
    assert_eq!(
        (text(&sides.old.content), text(&sides.new.content)),
        ("zero\n".into(), "one\n".into())
    );
    let names = (
        "diff.side.text On Disk".to_owned(),
        "diff.side.file a.txt".to_owned(),
    );
    assert_eq!(label(&sides), names);
    documents.open("a.txt");
    let open = read(&running, &key).unwrap();
    assert!(open.version.is_some(), "a revert edits the open document");

    let two = [
        ("text", "{}"),
        ("title", "Before"),
        ("new-text", "[]"),
        ("new-title", "After"),
        ("language", "json"),
    ];
    let _ = command(&two);
    let sides = read(&running, &DiffKey::texts("Before", "After")).unwrap();
    assert_eq!(text(&sides.new.content), "[]");
    assert_eq!((&*sides.language, sides.version), ("json", None));

    let error = command(&[("text", ""), ("title", "On Disk")]).unwrap_err();
    assert_eq!(error.code, "commands.invalid-arguments");
}

/// GIT-3: new in the index, untracked, deleted, renamed in the index, binary: each side says what it has.
#[test]
fn git3_new_untracked_deleted_renamed_and_binary_files() {
    let fixture = Fixture::new();
    let root = fixture.repository("kinds");
    write(&root.join("move-me.txt"), "a\nb\nc\nd\ne\n");
    std::fs::write(root.join("logo.png"), b"PNG\0\x01\x02").unwrap();
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "kinds"]);
    write(&root.join("staged.txt"), "new\n");
    fixture.git(&root, &["add", "staged.txt"]);
    fixture.git(&root, &["mv", "move-me.txt", "moved.txt"]);
    std::fs::remove_file(root.join("a.txt")).unwrap();
    let running = start(&root, Start::default());
    running.settled();
    let documents = &running.host.documents;
    documents.add_file("staged.txt", "new\n");
    documents.add_file("untracked.txt", "mine\n");
    documents.add_file("moved.txt", "a\nb\nc\nd\ne\n");

    let staged = read(&running, &DiffKey::working("staged.txt")).unwrap();
    assert_eq!(staged.old.content, Content::Absent);
    assert!(!staged.untracked);
    let untracked = read(&running, &DiffKey::working("untracked.txt")).unwrap();
    assert_eq!(untracked.old.content, Content::Absent);
    assert!(untracked.untracked);
    let deleted = read(&running, &DiffKey::working("a.txt")).unwrap();
    assert_eq!(text(&deleted.old.content), "one\ntwo\nthree\n");
    assert_eq!(deleted.new.content, Content::Absent);
    let renamed = read(&running, &DiffKey::working("moved.txt")).unwrap();
    assert_eq!(renamed.old.path, "move-me.txt");
    assert_eq!(text(&renamed.old.content), "a\nb\nc\nd\ne\n");
    assert_eq!(renamed.new.path, "moved.txt");
    let binary = read(&running, &DiffKey::working("logo.png")).unwrap();
    assert_eq!(
        binary.old.content,
        Content::Bytes(b"PNG\0\x01\x02".as_slice().into())
    );
    let difference = diff::Difference::new(binary.old, binary.new);
    assert!(difference.is_binary());
}

/// GIT-3: against the document the old side has `\n` for CRLF, as the core has the text of a document: a file
/// with CRLF in the working tree is no change; Cyrillic stays.
#[test]
fn git3_crlf_of_the_working_tree_is_no_change_against_the_document() {
    let fixture = Fixture::new();
    let root = fixture.repository("crlf");
    write(&root.join(".gitattributes"), "*.txt eol=crlf\n");
    write(&root.join("windows.txt"), "первая\nвторая\n");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "crlf"]);
    let running = start(&root, Start::default());
    running.settled();
    // What the core gives of the file with CRLF on the disk: `\n`.
    running
        .host
        .documents
        .add_file("windows.txt", "первая\nвторая\n");
    let sides = read(&running, &DiffKey::working("windows.txt")).unwrap();
    assert_eq!(text(&sides.old.content), "первая\nвторая\n");
    let difference = diff::Difference::new(sides.old, sides.new);
    assert_eq!(difference.change(), diff::Change::Unchanged);
}

/// GIT-3, steps 6 and 8: the index against HEAD, and a file of a commit against its parent, as git has them,
/// with CRLF; a commit the repository does not have is said.
#[test]
fn git3_the_index_and_a_commit_against_its_parent() {
    let fixture = Fixture::new();
    let root = fixture.repository("revisions");
    write(&root.join("a.txt"), "one\r\ntwo\nthree\n");
    fixture.git(&root, &["commit", "-q", "-am", "second"]);
    write(&root.join("a.txt"), "staged\n");
    fixture.git(&root, &["add", "a.txt"]);
    write(&root.join("a.txt"), "working\n");
    let running = start(&root, Start::default());
    running.settled();

    let staged = read(&running, &DiffKey::staged("a.txt")).unwrap();
    assert_eq!(text(&staged.old.content), "one\r\ntwo\nthree\n");
    assert_eq!(text(&staged.new.content), "staged\n");
    assert_eq!(label(&staged).1, "diff.side.index ");

    let id = fixture.git(&root, &["rev-parse", "HEAD"]);
    let commit = read(&running, &DiffKey::in_commit(&id, "a.txt", None)).unwrap();
    assert_eq!(text(&commit.old.content), "one\ntwo\nthree\n");
    assert_eq!(text(&commit.new.content), "one\r\ntwo\nthree\n");
    let short: String = id.chars().take(7).collect();
    assert_eq!(
        label(&commit),
        (
            format!("diff.side.parent {short}"),
            format!("diff.side.commit {short}")
        )
    );
    let first = fixture.git(&root, &["rev-parse", "HEAD^"]);
    let added = read(&running, &DiffKey::in_commit(&first, "a.txt", None)).unwrap();
    assert_eq!(
        added.old.content,
        Content::Absent,
        "the first commit has no parent"
    );
    let unknown = DiffKey::in_commit("0123456789abcdef0123456789abcdef01234567", "a.txt", None);
    assert_eq!(read(&running, &unknown), Err(Problem::UnknownRevision));
    let unknown = DiffKey::between(&id, &"1".repeat(40), "a.txt", None);
    assert_eq!(
        read(&running, &unknown),
        Err(Problem::UnknownRevision),
        "no server is asked where the person is not logged in"
    );
}

/// GIT-3: a project without a repository says so, after the plugin looked for one; a file outside of the
/// working tree too.
#[test]
fn git3_no_repository_and_a_file_outside_of_it() {
    let fixture = Fixture::new();
    let root = fixture.path("plain");
    std::fs::create_dir_all(&root).unwrap();
    let running = start(&root, Start::default());
    assert_eq!(
        read(&running, &DiffKey::working("a.txt")),
        Err(Problem::NoRepository)
    );
    let repository = fixture.repository("outside");
    let running = start(&repository, Start::default());
    let outside = fixture.path("plain/x.txt");
    let key = DiffKey::working(outside.to_str().unwrap());
    assert_eq!(read(&running, &key), Err(Problem::OutsideOfTheRepository));
}

/// GIT-3: a commit moves HEAD: the open differences hear of it and read their old side again.
#[test]
fn git3_the_differences_hear_that_head_moved() {
    let fixture = Fixture::new();
    let root = fixture.repository("moves");
    let running = start(&root, Start::default());
    running.settled();
    let source = diff::source(&running.git);
    // No file is watched: what comes is the news of the repository, not the one of the file that is written.
    let watch = source.changes().watch(Vec::new());
    let seen = watch.seen();
    write(&root.join("a.txt"), "one\ntwo\nthree\nfour\n");
    fixture.git(&root, &["commit", "-q", "-am", "four"]);
    let deadline = Instant::now() + Duration::from_secs(20);
    while watch.seen() == seen {
        assert!(Instant::now() < deadline, "the difference was not told");
        std::thread::sleep(Duration::from_millis(10));
    }
    running.settled();
    running
        .host
        .documents
        .add_file("a.txt", "one\ntwo\nthree\nfour\n");
    let sides = read(&running, &DiffKey::working("a.txt")).unwrap();
    assert_eq!(text(&sides.old.content), "one\ntwo\nthree\nfour\n");
}

/// PL-13, question 25 of docs/decisions/0050: the layout of the differences, two columns or one, is what the
/// last switch chose, also in the next run of the application: the plugin keeps it in its global store.
#[test]
fn pl13_the_layout_of_the_differences_is_kept_between_the_runs() {
    use std::sync::Arc;

    use webcyclone_core::{
        DataStores, ProjectPaths, StorageService,
        api::{Host, storage::Store},
        testing::{TestHost, ThreadRuntime},
    };

    let dir = tempfile::tempdir().unwrap();
    let project = Arc::new(ProjectPaths::new(dir.path()).unwrap());
    let data = dir.path().join("data/plugin-data");
    // One run of the application: its stores, and the plugin with the host the registry would make for it.
    let run = || {
        let stores = DataStores::with_delay(
            Some(data.clone()),
            Arc::new(|_| {}),
            Arc::new(ThreadRuntime),
            Duration::from_secs(3600),
        );
        let storage = StorageService::new(stores, project.clone()).of("git");
        wait(storage.read());
        let test = TestHost::new(Arc::new(ThreadRuntime));
        let host = Host {
            storage: Arc::new(storage),
            ..test.host()
        };
        let (_, git) = webcyclone_builtin_git::with_handle(host.clone());
        (git, host)
    };
    let (git, host) = run();
    assert!(git.diffs_are_split(), "two columns at first");
    git.set_diffs_split(false);
    assert!(!git.diffs_are_split());
    wait(host.storage.flush(Store::Global)).unwrap();
    let text = std::fs::read_to_string(data.join("git/global.toml")).unwrap();
    assert!(text.contains("\"diff.layout\" = \"unified\""), "{text}");

    let (git, _) = run();
    assert!(
        !git.diffs_are_split(),
        "the next run has the layout the last switch chose"
    );
    git.set_diffs_split(true);
    assert!(git.diffs_are_split());
}

/// UI-28, decision 62 of the plan of step 6b: the list a difference goes through is the one it was opened from — the
/// files of a commit of the log, the files that differ from a revision in the working tree, the files of the window
/// Commit; a difference of one file has none. Jump to Source opens the working file at the line of the new side, and
/// for a side that is a revision at the line of the working file that is there now.
#[test]
fn ui28_the_lists_of_the_differences_and_jump_to_source() {
    let fixture = Fixture::new();
    let root = fixture.repository("lists");
    let first = fixture.git(&root, &["rev-parse", "HEAD"]);
    write(&root.join("a.txt"), "one\ntwo\nTHREE\n");
    write(&root.join("c.txt"), "c\n");
    fixture.git(&root, &["add", "a.txt", "c.txt"]);
    fixture.git(&root, &["commit", "-q", "-m", "second"]);
    let second = fixture.git(&root, &["rev-parse", "HEAD"]);
    // The working file: two lines above the ones of the commit.
    write(&root.join("a.txt"), "zero\nhalf\none\ntwo\nTHREE\n");
    write(&root.join("b.txt"), "b\n");
    let running = start(&root, Start::default());
    running.settled();
    let source = diff::source(&running.git);
    let files = |key: &DiffKey| {
        wait(source.files(key)).map(|keys| keys.iter().map(DiffKey::encode).collect::<Vec<_>>())
    };

    let in_commit = DiffKey::in_commit(&second, "c.txt", None);
    assert_eq!(
        files(&in_commit),
        Some(vec![
            DiffKey::in_commit(&second, "a.txt", None).encode(),
            in_commit.encode(),
        ])
    );
    let against = DiffKey::against_working(&first, "a.txt");
    assert_eq!(
        files(&against),
        Some(vec![
            against.encode(),
            DiffKey::against_working(&first, "c.txt").encode(),
        ]),
        "b.txt is not known to git"
    );
    assert_eq!(files(&DiffKey::working("a.txt")), None);
    assert_eq!(files(&DiffKey::staged("a.txt")), None);
    let for_commit = files(&DiffKey::for_commit("a.txt"));
    assert_eq!(
        for_commit,
        Some(vec![
            DiffKey::for_commit("a.txt").encode(),
            DiffKey::for_commit("b.txt").encode(),
        ])
    );

    // The documents of the core for the tests know the working file.
    running
        .host
        .documents
        .add_file("a.txt", "zero\nhalf\none\ntwo\nTHREE\n");
    let opened = || running.host.log.lock().unwrap().clone();
    wait(source.jump(&DiffKey::working("a.txt"), 3)).unwrap();
    // The third line of the commit (from zero, 2) is the fifth of the working file (4).
    wait(source.jump(&DiffKey::in_commit(&second, "a.txt", None), 2)).unwrap();
    // The command runs after the call that asked for it.
    let deadline = Instant::now() + Duration::from_secs(20);
    let opened = loop {
        let opened: Vec<String> = opened()
            .into_iter()
            .filter(|line| line.starts_with("open "))
            .collect();
        if opened.len() >= 2 || Instant::now() > deadline {
            break opened;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(opened.len(), 2, "{opened:?}");
    assert!(opened[0].starts_with("open a.txt 3:0"), "{opened:?}");
    assert!(opened[1].starts_with("open a.txt 4:0"), "{opened:?}");
    let gone = DiffKey::in_commit(&second, "gone.txt", None);
    assert!(
        wait(source.jump(&gone, 0)).is_err(),
        "not in the working tree"
    );
}

/// GT-142: a side that is a commit says whose it is, when it was made and its whole message; the parent of a commit is
/// another commit; the index and the working file say nothing.
#[test]
fn g48_gt142_a_side_says_whose_commit_it_is() {
    let fixture = Fixture::new();
    let root = fixture.repository("about");
    write(&root.join("a.txt"), "one\n2\nthree\n");
    fixture.git(&root, &["commit", "-qam", "Second\n\nWith the reason."]);
    let head = fixture.git(&root, &["rev-parse", "HEAD"]);
    let parent = fixture.git(&root, &["rev-parse", "HEAD^"]);
    let running = start(&root, Start::default());
    running.settled();
    running.host.documents.add_file("a.txt", "one\n2\nthree\n");
    let sides = read(&running, &DiffKey::in_commit(&head, "a.txt", None)).unwrap();
    let said = |side: &diff::Side, name: &str| {
        let about = side.about.as_ref().expect("a commit");
        let mut arguments = about.arguments.iter();
        let argument = arguments.find(|argument| argument.name == name);
        argument.unwrap().value.clone()
    };
    assert_eq!(said(&sides.new, "revision"), head);
    assert_eq!(said(&sides.old, "revision"), parent);
    assert_eq!(said(&sides.new, "message"), "Second\n\nWith the reason.");
    assert!(!said(&sides.new, "author").is_empty());
    assert_eq!(said(&sides.new, "date").len(), "2026-12-25 12:00".len());
    let working = read(&running, &DiffKey::working("a.txt")).unwrap();
    assert_eq!(said(&working.old, "revision"), head);
    assert_eq!(working.new.about, None);
}
