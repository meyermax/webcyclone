//! The history follows a project (U18, UI-159, docs/decisions/0193). The watcher is not here: a test says what it heard.

use std::sync::atomic::{AtomicUsize, Ordering};

use futures_lite::future::block_on;

use super::*;
use crate::{api::project::ChangeKind, watcher::ChangedFile};

struct Project {
    root: tempfile::TempDir,
    data: tempfile::TempDir,
    told: Arc<AtomicUsize>,
}

fn wanted() -> Wanted {
    Wanted {
        is_on: true,
        days: 5,
        megabytes: 10,
        without: Vec::new(),
    }
}

impl Project {
    fn new(files: &[(&str, &str)]) -> Self {
        let this = Self {
            root: tempfile::tempdir().unwrap(),
            data: tempfile::tempdir().unwrap(),
            told: Arc::default(),
        };
        files.iter().for_each(|(path, text)| this.write(path, text));
        this
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.root.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn remove(&self, path: &str) {
        let file = self.root.path().join(path);
        match file.is_dir() {
            true => fs::remove_dir_all(file).unwrap(),
            false => fs::remove_file(file).unwrap(),
        }
    }

    /// The history as the next window has it, after its first look.
    fn opened(&self, wanted: Wanted) -> LocalHistory {
        let paths = Arc::new(ProjectPaths::new(self.root.path()).unwrap());
        let told = self.told.clone();
        let user = Paths::new(self.data.path());
        let history = LocalHistory::new(Some(&user), paths, wanted, move || {
            told.fetch_add(1, Ordering::Relaxed);
        });
        block_on(look_everywhere(&history.0));
        history
    }

    /// Every byte that the histories have on the disk.
    fn on_the_disk(&self) -> Vec<u8> {
        let all = fs::read_dir(self.data.path().join(DIRECTORY)).unwrap();
        let files = all.map(|entry| entry.unwrap().path().join("history"));
        files.flat_map(|file| fs::read(file).unwrap()).collect()
    }
}

/// The watcher heard of these.
fn hears(history: &LocalHistory, paths: &[&str]) {
    let files = paths.iter().map(|path| ChangedFile {
        path: (*path).to_owned(),
        kind: ChangeKind::Changed,
        id: None,
    });
    let changes = ProjectChanges {
        files: files.collect(),
        ..ProjectChanges::default()
    };
    block_on(heard(&history.0, &changes));
}

fn text(history: &LocalHistory, was: Was) -> Option<String> {
    let id = was.text()?;
    Some(String::from_utf8(history.text(id).unwrap()).unwrap())
}

/// The changes of the last record: a path, what was, what is.
fn last(history: &LocalHistory) -> Vec<(String, Option<String>, Option<String>)> {
    let records = history.records();
    let Some(What::Files { changes, .. }) = records.last().map(|record| &record.what) else {
        return Vec::new();
    };
    let changes = changes.iter().map(|change| {
        let of = |was| text(history, was);
        (change.path.clone(), of(change.before), of(change.after))
    });
    changes.collect()
}

fn some(text: &str) -> Option<String> {
    Some(text.to_owned())
}

/// UI-159: an edit, a new file and a deleted directory, whoever made them; what was there before the history is no change.
#[test]
fn u18_ui159_every_change_is_kept() {
    let project = Project::new(&[("a.ts", "one"), ("src/b.ts", "b"), ("src/deep/c.ts", "c")]);
    let history = project.opened(wanted());
    assert_eq!(history.condition(), Condition::Ready);
    assert_eq!(history.records(), []);

    project.write("a.ts", "two!");
    hears(&history, &["a.ts"]);
    let changed = ("a.ts".to_owned(), some("one"), some("two!"));
    assert_eq!(last(&history), [changed]);
    let told = project.told.load(Ordering::Relaxed);
    // Nothing is new in it.
    hears(&history, &["a.ts"]);
    assert_eq!(history.records().len(), 1);
    assert_eq!(project.told.load(Ordering::Relaxed), told);

    project.write("new/d.ts", "d");
    hears(&history, &["new"]);
    assert_eq!(last(&history), [("new/d.ts".to_owned(), None, some("d"))]);

    project.remove("src");
    hears(&history, &["src"]);
    let gone = [
        ("src/b.ts".to_owned(), some("b"), None),
        ("src/deep/c.ts".to_owned(), some("c"), None),
    ];
    assert_eq!(last(&history), gone);
    assert_eq!(history.records().len(), 3);
    assert!(project.told.load(Ordering::Relaxed) > told);
}

/// UI-159: what changed while nobody looked is found when the project opens again; the events that were lost are found by
/// a look at everything.
#[test]
fn u18_ui159_changes_nobody_saw_are_found() {
    let project = Project::new(&[("a.ts", "one"), ("b.ts", "b"), ("dir/c.ts", "c")]);
    drop(project.opened(wanted()));
    project.write("a.ts", "two!");
    project.remove("b.ts");
    // A directory in place of a file and a file in place of a directory.
    project.write("b.ts/d.ts", "d");
    project.remove("dir");
    project.write("dir", "file");
    let history = project.opened(wanted());
    let mut found = last(&history);
    found.sort();
    let expected = [
        ("a.ts".to_owned(), some("one"), some("two!")),
        ("b.ts".to_owned(), some("b"), None),
        ("b.ts/d.ts".to_owned(), None, some("d")),
        ("dir".to_owned(), None, some("file")),
        ("dir/c.ts".to_owned(), some("c"), None),
    ];
    assert_eq!(found, expected);
    let while_closed =
        |record: &Record| matches!(record.what, What::Files { while_closed, .. } if while_closed);
    assert!(while_closed(&history.records()[0]));

    project.write("a.ts", "three");
    let lost = ProjectChanges {
        everything: true,
        ..ProjectChanges::default()
    };
    block_on(heard(&history.0, &lost));
    assert_eq!(
        last(&history),
        [("a.ts".to_owned(), some("two!"), some("three"))]
    );
    assert!(!while_closed(&history.records()[1]));
    project.write("dir2/e.ts", "e");
    let rescan = ProjectChanges {
        rescan: vec!["dir2".into()],
        ..ProjectChanges::default()
    };
    block_on(heard(&history.0, &rescan));
    assert_eq!(last(&history), [("dir2/e.ts".to_owned(), None, some("e"))]);
}

/// The brief of U18: the ignored files and the secrets are not written; when the rules begin to leave a file out, what
/// was kept of it goes from the disk at once, and one they let in is no new file.
#[test]
fn u18_ui159_what_is_left_out_is_not_on_the_disk() {
    let secret = "a password that nobody may read";
    let project = Project::new(&[
        (".gitignore", "build/\n"),
        (".env", secret),
        ("build/out.js", secret),
        ("notes.txt", "my own words"),
        ("a.ts", "a"),
    ]);
    let history = project.opened(wanted());
    project.write("a.ts", "aa");
    project.write(".env", &format!("{secret}!"));
    project.write("build/out.js", "other");
    hears(&history, &["a.ts", ".env", "build/out.js", "build"]);
    assert_eq!(last(&history), [("a.ts".to_owned(), some("a"), some("aa"))]);
    let has = |project: &Project, words: &str| {
        let bytes = project.on_the_disk();
        bytes.windows(words.len()).any(|it| it == words.as_bytes())
    };
    assert!(has(&project, "notes.txt") && !has(&project, "build/out.js"));
    assert!(!has(&project, "\".env\""));

    project.write("notes.txt", "other words");
    hears(&history, &["notes.txt"]);
    assert_eq!(history.records().len(), 2);
    project.write(".gitignore", "notes.txt\n");
    project.write("new.ts", "new");
    hears(&history, &[".gitignore", "new.ts"]);
    assert!(!has(&project, "notes.txt"));
    // `build` is let in: its file was there before. The new file is a new one.
    let mut paths: Vec<_> = last(&history).into_iter().map(|(path, ..)| path).collect();
    paths.sort();
    assert_eq!(paths, [".gitignore", "new.ts"]);
    assert!(has(&project, "build/out.js"));
    assert_eq!(history.records().len(), 2, "the one of the notes went");

    let without = vec!["*.js".to_owned()];
    let fewer = Wanted {
        without,
        ..wanted()
    };
    block_on(history.want(fewer));
    assert!(!has(&project, "build/out.js"));
}

/// UI-159: the states of a file, the last one first, through another name; the last one is that it is gone.
#[test]
fn u18_ui159_the_states_of_a_file() {
    let project = Project::new(&[("old.ts", "one"), ("other.ts", "x")]);
    let history = project.opened(wanted());
    let states = |path: &str| {
        let states = history.states(path).into_iter();
        let states = states.map(|state| {
            let is_first = state.record.is_none();
            (state.path, text(&history, state.was), is_first)
        });
        states.collect::<Vec<_>>()
    };
    let state = |path: &str, text: Option<&str>, is_first| {
        (path.to_owned(), text.map(str::to_owned), is_first)
    };
    assert_eq!(states("old.ts"), [state("old.ts", Some("one"), true)]);
    assert_eq!(states("never.ts"), []);
    project.write("old.ts", "two!");
    hears(&history, &["old.ts"]);
    let root = project.root.path();
    fs::rename(root.join("old.ts"), root.join("new.ts")).unwrap();
    hears(&history, &["old.ts", "new.ts"]);
    project.write("new.ts", "three");
    project.write("other.ts", "xx");
    hears(&history, &["new.ts", "other.ts"]);
    project.remove("new.ts");
    hears(&history, &["new.ts"]);
    let expected = [
        state("new.ts", None, false),
        state("new.ts", Some("three"), false),
        state("new.ts", Some("two!"), false),
        state("old.ts", Some("two!"), false),
        state("old.ts", Some("one"), true),
    ];
    assert_eq!(states("new.ts"), expected);
    // Under the old name it is gone since then.
    let old = states("old.ts");
    assert_eq!(old[0], state("old.ts", None, false));
    assert_eq!(old[1..], expected[3..]);
}

/// UI-159: what to give back for a directory at a moment: the files that changed since, what they were then.
#[test]
fn u18_ui159_a_directory_at_a_moment() {
    let project = Project::new(&[("src/a.ts", "a"), ("src/b.ts", "b"), ("srcs/c.ts", "c")]);
    let history = project.opened(wanted());
    let steps: [&[(&str, Option<&str>)]; 4] = [
        &[("src/a.ts", Some("aa")), ("srcs/c.ts", Some("cc"))],
        &[("src/b.ts", None)],
        &[("src/new.ts", Some("new"))],
        &[("src/a.ts", Some("a"))],
    ];
    for step in steps {
        for (path, text) in step {
            match text {
                Some(text) => project.write(path, text),
                None => project.remove(path),
            }
        }
        let paths: Vec<&str> = step.iter().map(|(path, _)| *path).collect();
        hears(&history, &paths);
    }
    let numbers: Vec<u64> = history.records().iter().map(|it| it.number).collect();
    let of = |files: Vec<(String, Was)>| {
        let files = files.into_iter();
        let files = files.map(|(path, was)| (path, text(&history, was)));
        files.collect::<Vec<_>>()
    };
    let file = |path: &str, text: Option<&str>| (path.to_owned(), text.map(str::to_owned));
    // `a.ts` is what it was again.
    let at_first = [file("src/b.ts", Some("b")), file("src/new.ts", None)];
    assert_eq!(of(history.before(numbers[0], "src")), at_first);
    let after_the_first = [
        file("src/a.ts", Some("aa")),
        file("src/b.ts", Some("b")),
        file("src/new.ts", None),
    ];
    assert_eq!(of(history.after(numbers[0], "src")), after_the_first);
    assert_eq!(of(history.before(numbers[0], "")).len(), 3);
    assert_eq!(of(history.after(numbers[3], "")), []);
    assert_eq!(of(history.before(numbers[1], "src/b.ts")), at_first[..1]);
}

/// A file that is too big is there without its text: a change of it is told, nothing of it is written.
#[test]
fn u18_ui159_a_big_file_has_no_text() {
    let project = Project::new(&[("a.ts", "a")]);
    let history = project.opened(wanted());
    let big = "x".repeat(BIGGEST_FILE as usize + 1);
    project.write("a.ts", &big);
    hears(&history, &["a.ts"]);
    let states = history.states("a.ts");
    assert_eq!(states[0].was, Was::NotKept);
    assert_eq!(text(&history, states[1].was), some("a"));
    project.write("a.ts", &big[1..]);
    hears(&history, &["a.ts"]);
    assert_eq!(
        history.states("a.ts")[0].was,
        Was::Text(TextId::of(&big.as_bytes()[1..]))
    );
}

/// The person turns it off: nothing more is written, and what is there is there when it is on again. Clear takes
/// everything away; what the files are now is kept again.
#[test]
fn u18_ui159_the_history_is_turned_off_and_cleared() {
    let project = Project::new(&[("a.ts", "one")]);
    let history = project.opened(wanted());
    project.write("a.ts", "two!");
    hears(&history, &["a.ts"]);
    let off = Wanted {
        is_on: false,
        ..wanted()
    };
    block_on(history.want(off));
    assert_eq!(
        (history.condition(), history.records().len()),
        (Condition::Off, 0)
    );
    let before = project.on_the_disk();
    project.write("a.ts", "three");
    hears(&history, &["a.ts"]);
    assert_eq!(project.on_the_disk(), before);
    block_on(history.want(wanted()));
    assert_eq!(history.condition(), Condition::Ready);
    assert_eq!(
        last(&history),
        [("a.ts".to_owned(), some("two!"), some("three"))]
    );

    history.label("before the merge");
    let named = history.records().pop().unwrap().what;
    assert_eq!(named, What::Label("before the merge".into()));
    block_on(history.clear());
    assert_eq!(history.records(), []);
    assert_eq!(text(&history, history.states("a.ts")[0].was), some("three"));

    // Another window of another process.
    let paths = Arc::new(ProjectPaths::new(project.root.path()).unwrap());
    let user = Paths::new(project.data.path());
    let second = LocalHistory::new(Some(&user), paths.clone(), wanted(), || {});
    block_on(look_everywhere(&second.0));
    assert_eq!(second.condition(), Condition::Elsewhere);
    let nowhere = LocalHistory::new(None, paths, wanted(), || {});
    block_on(look_everywhere(&nowhere.0));
    assert_eq!(nowhere.condition(), Condition::Off);
}
