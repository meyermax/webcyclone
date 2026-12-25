//! Show History (G15, docs/decisions/0197) on real repositories: the commits of a file through its renames against `git log
//! --follow`, what the source gives of each of them, and the command.

use std::{path::Path, sync::Arc};

use webcyclone_builtin_git::{
    history::{file::HISTORY, show::SHOW_HISTORY},
    log::{
        self, AskedFile, ChangeKind, ChangedFile, Combined, Fed, Filter, LogSource, ObjectId,
        several::combined,
    },
};
use webcyclone_core::{api::commands::Argument, testing::wait};

use super::{
    branching::start_in,
    history::{asked, element, id, three},
    support::{Fixture, Running, Start, write},
};

fn commit_all(fixture: &Fixture, root: &Path, message: &str) {
    fixture.git(root, &["add", "-A"]);
    fixture.git(root, &["commit", "-q", "-m", message]);
}

/// `a.txt` with enough lines to be known after a change, renamed twice; the commits beside it change something else.
fn renamed(fixture: &Fixture) -> std::path::PathBuf {
    let root = fixture.repository("renamed");
    let text = |first: &str| format!("{first}\n{}", "a line of the file\n".repeat(20));
    write(&root.join("a.txt"), &text("one"));
    commit_all(fixture, &root, "many lines");
    write(&root.join("other.txt"), "other\n");
    commit_all(fixture, &root, "beside it");
    std::fs::create_dir(root.join("sub")).unwrap();
    fixture.git(&root, &["mv", "a.txt", "sub/b.txt"]);
    write(&root.join("sub/b.txt"), &text("two"));
    commit_all(fixture, &root, "renamed and changed");
    write(&root.join("sub/b.txt"), &text("three"));
    commit_all(fixture, &root, "changed");
    fixture.git(&root, &["mv", "sub/b.txt", "c.txt"]);
    commit_all(fixture, &root, "renamed");
    // Another file under the first name is not this one.
    write(&root.join("a.txt"), "a new file\n");
    commit_all(fixture, &root, "the name again");
    root
}

fn history_of(running: &Running, path: &str, from: Option<&str>) -> Arc<dyn LogSource> {
    let asked = AskedFile {
        path: path.into(),
        from: from.map(|id| ObjectId::from_hex(id.as_bytes()).unwrap()),
    };
    log::source(&running.git).history_of(&asked).unwrap()
}

/// The subjects of the commits that a source gives for its own filter, and their ids.
fn read(source: &Arc<dyn LogSource>) -> (Vec<String>, Vec<ObjectId>) {
    read_with(source, &source.state().filter())
}

fn read_with(source: &Arc<dyn LogSource>, filter: &Filter) -> (Vec<String>, Vec<ObjectId>) {
    let reading = source.read(filter);
    let (mut subjects, mut ids) = (Vec::new(), Vec::new());
    while let Some(fed) = wait(reading.next()) {
        match fed {
            Fed::Part(part) => {
                assert!(part.graph.is_none(), "a flat list");
                for commit in part.commits {
                    subjects.push(commit.subject.to_string());
                    ids.push(commit.id);
                }
            }
            Fed::Failed(error) => panic!("{error}"),
            _ => {}
        }
    }
    (subjects, ids)
}

/// G15, GT-120: the commits of a file go on under its earlier names, as `git log --follow` has them, and of each of them
/// the source gives the file only, under the name it had there.
#[test]
fn g15_gt120_the_history_follows_the_renames() {
    let fixture = Fixture::new();
    let root = renamed(&fixture);
    let running = start_in(&fixture, &root, Start::default());
    let source = history_of(&running, "c.txt", None);
    assert_eq!(source.file().map(|file| file.path.as_str()), Some("c.txt"));
    let (subjects, ids) = read(&source);
    let expected = [
        "renamed",
        "changed",
        "renamed and changed",
        "many lines",
        "first",
    ];
    assert_eq!(subjects, expected);
    let arguments = ["log", "--follow", "--format=%H", "--", "c.txt"];
    let of_git = fixture.git(&root, &arguments);
    let of_git: Vec<ObjectId> = of_git
        .lines()
        .map(|id| ObjectId::from_hex(id.as_bytes()).unwrap())
        .collect();
    assert_eq!(ids, of_git);
    let details: Vec<_> = ids
        .iter()
        .map(|id| wait(source.details(*id)).unwrap())
        .collect();
    let files = details.iter().map(|details| {
        let [file] = details.files.as_slice() else {
            panic!("not the file alone: {details:?}");
        };
        format!("{} {}", file.path, file.old_path.as_deref().unwrap_or("-"))
    });
    let expected = [
        "c.txt sub/b.txt",
        "sub/b.txt -",
        "sub/b.txt a.txt",
        "a.txt -",
        "a.txt -",
    ];
    assert_eq!(files.collect::<Vec<_>>(), expected);
    // Several of them are one change from the first name to the last.
    let [
        Combined {
            file,
            oldest,
            newest,
            ..
        },
    ] = &combined(&details[..3])[..]
    else {
        panic!("one file");
    };
    let shown = (
        file.path.as_str(),
        file.old_path.as_deref(),
        *oldest,
        *newest,
    );
    assert_eq!(shown, ("c.txt", Some("a.txt"), ids[2], ids[0]));

    // The file that has the first name now has its own commit.
    let source = history_of(&running, "a.txt", None);
    let (subjects, of_the_name) = read(&source);
    let expected = [
        "the name again",
        "renamed and changed",
        "many lines",
        "first",
    ];
    assert_eq!(subjects, expected);
    let details = wait(source.details(of_the_name[1])).unwrap();
    let gone = ChangedFile {
        kind: ChangeKind::Deleted,
        path: "a.txt".into(),
        old_path: None,
    };
    assert_eq!(details.files, [gone], "the commit took the name away");
    let (subjects, _) = read(&history_of(
        &running,
        "sub/b.txt",
        Some(&ids[1].to_string()),
    ));
    assert_eq!(
        subjects,
        ["changed", "renamed and changed", "many lines", "first"]
    );
}

/// G15, GT-120: a merge that has the file of one of its parents did not change it; one that put two changes together did.
/// The current branch is read first, every branch when it is asked for.
#[test]
fn g15_gt120_the_merges_and_the_branches_of_a_history() {
    let fixture = Fixture::new();
    let root = fixture.repository("merges");
    let lines = |first: &str, last: &str| format!("{first}\n{}{last}\n", "middle\n".repeat(9));
    write(&root.join("a.txt"), &lines("1", "9"));
    commit_all(&fixture, &root, "lines");
    fixture.git(&root, &["switch", "-q", "-c", "one"]);
    write(&root.join("a.txt"), &lines("ONE", "9"));
    commit_all(&fixture, &root, "of one");
    fixture.git(&root, &["switch", "-q", "main"]);
    fixture.commit(&root, "b.txt", "b\n", "beside it");
    fixture.git(&root, &["merge", "-q", "--no-ff", "-m", "takes one", "one"]);
    fixture.git(&root, &["switch", "-q", "-c", "two"]);
    write(&root.join("a.txt"), &lines("TWO", "9"));
    commit_all(&fixture, &root, "of two");
    fixture.git(&root, &["switch", "-q", "main"]);
    write(&root.join("a.txt"), &lines("ONE", "NINE"));
    commit_all(&fixture, &root, "of main");
    fixture.git(
        &root,
        &["merge", "-q", "--no-ff", "-m", "both changes", "two"],
    );
    fixture.git(&root, &["switch", "-q", "-c", "ahead"]);
    write(&root.join("a.txt"), "short\n");
    commit_all(&fixture, &root, "elsewhere");
    fixture.git(&root, &["switch", "-q", "main"]);
    let running = start_in(&fixture, &root, Start::default());
    let source = history_of(&running, "a.txt", None);
    let (mut subjects, _) = read(&source);
    assert_eq!(subjects.first().map(String::as_str), Some("both changes"));
    subjects.sort();
    let expected = [
        "both changes",
        "first",
        "lines",
        "of main",
        "of one",
        "of two",
    ];
    assert_eq!(subjects, expected);
    source.state().set_branch(None);
    let (subjects, _) = read(&source);
    assert_eq!(subjects.first().map(String::as_str), Some("elsewhere"));
    assert_eq!(subjects.len(), 7);
}

/// G15: the history hears that the repository changed, as the log does, while somebody has it.
#[test]
fn g15_the_history_hears_of_a_commit() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let running = start_in(&fixture, &root, Start::default());
    let source = history_of(&running, "b.txt", None);
    let seen = source.state().seen();
    log::source(&running.git).state().repository_changed();
    assert!(source.state().news(seen).repository);
}

/// G15, GT-120, GT-122: Show History of the file of a tab, of a row of the window Project and of a path asks the window for
/// the history of the file; of a folder it puts the filter of its path on the log. What is not in the last commit has none,
/// and the person is told. A project that is not trusted may look.
#[test]
fn g15_gt120_gt122_the_command() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    fixture.commit(&root, "sub/e.txt", "e\n", "fourth");
    write(&root.join("new.txt"), "new\n");
    let how = Start {
        trusted: false,
        ..Start::default()
    };
    let running = start_in(&fixture, &root, how);
    let state = log::source(&running.git).state().clone();
    let shows = |arguments: Vec<Argument>| {
        let seen = state.seen();
        running.command(SHOW_HISTORY, arguments).unwrap();
        let news = state.news(seen);
        (
            asked(&running),
            news.file.map(|file| file.path),
            news.in_front,
        )
    };
    let window = || vec!["show git.log with focus".to_owned()];
    let of_a_file = |path: &str| (window(), Some(path.to_owned()), false);
    assert_eq!(shows(element("sub/e.txt")), of_a_file("sub/e.txt"));
    let whole = root.join("b.txt");
    let path = vec![Argument::new("path", whole.to_str().unwrap())];
    assert_eq!(shows(path), of_a_file("b.txt"));
    assert_eq!(shows(Vec::new()), (Vec::new(), None, false));
    assert_eq!(
        running.the_told(),
        "git.no-file-for-history: Open a file to see its history"
    );
    let documents = &running.host.documents;
    documents.add_file("c.txt", "c\n");
    documents.open("c.txt");
    assert_eq!(shows(Vec::new()), of_a_file("c.txt"));

    state.set_author(Some("Tester".into()));
    assert_eq!(shows(element("sub")), (window(), None, true));
    let filter = Filter {
        path: Some("sub".into()),
        ..Filter::default()
    };
    assert_eq!(state.filter(), filter);

    assert_eq!(shows(element("new.txt")), (Vec::new(), None, false));
    let told = "git.no-history: new.txt is not in the last commit: it has no history yet";
    assert_eq!(running.the_told(), told);
}

/// G15, GT-115: History Up to Here of a file of a commit is asked for with the commit and the name the file had in it.
#[test]
fn g15_gt115_the_history_up_to_a_commit() {
    let fixture = Fixture::new();
    let root = renamed(&fixture);
    let changed = ObjectId::from_hex(id(&fixture, &root, "HEAD~2").as_bytes()).unwrap();
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    let seen = source.state().seen();
    let files = combined(&[wait(source.details(changed)).unwrap()]);
    wait(source.run_on_file(HISTORY, &files[0]));
    let expected = AskedFile {
        path: "sub/b.txt".into(),
        from: Some(changed),
    };
    assert_eq!(source.state().news(seen).file, Some(expected));
    assert_eq!(asked(&running), ["show git.log with focus"]);
}
