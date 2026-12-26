//! The window Conflicts on Rune (G20), with a source of the test.

use rune::{Key, KeyEvent, Mods, PhysicalInput, Runtime};

use super::*;
use crate::views::{
    merge::tests::FakeMerges,
    testing::{
        FakeHost, SIZE, Stage, click, double_click, focus, found, is_off, is_selected, label,
        press, run, settle, stage_of, wait_until, words_of,
    },
};

fn file(path: &str, yours: Did, theirs: Did) -> Conflict {
    Conflict {
        path: path.into(),
        in_project: Some(path.into()),
        yours,
        theirs,
    }
}

fn of_a_merge(files: &[Conflict]) -> Conflicts {
    Conflicts {
        files: files.to_vec(),
        waits: Some(InProgress::Merge),
    }
}

fn three() -> [Conflict; 3] {
    [
        file("a.ts", Did::Modified, Did::Modified),
        file("src/b.ts", Did::Deleted, Did::Modified),
        file("src/c.ts", Did::Added, Did::Added),
    ]
}

fn open(conflicts: Conflicts) -> (Runtime<Stage>, Rc<FakeHost>, Arc<FakeMerges>) {
    let source = FakeMerges::new();
    *source.conflicts.lock().unwrap() = Ok(conflicts);
    let view = Rc::new(ConflictsView::new(source.clone()));
    let (mut rt, host) = stage_of(view, SIZE, false);
    wait_until(&mut rt, "the files", |rt| {
        label(rt, SAYS).is_some_and(|says| !says.starts_with("Looking"))
    });
    (rt, host, source)
}

/// GT-150: a row for a file says what each side did; the buttons of the bar run the commands, and these take a side of the
/// selected files.
#[test]
fn g20_gt150_the_files_and_the_sides() {
    let (mut rt, host, source) = open(of_a_merge(&three()));
    assert_eq!(
        label(&rt, SAYS).as_deref(),
        Some("Merge: 3 files have conflicts")
    );
    let words = |rt: &Runtime<Stage>, path: &str| {
        let row = found(rt, &file_key(path)).expect("the row");
        words_of(rt, &row)
    };
    assert_eq!(words(&rt, "a.ts"), ["a.ts", "Modified", "Modified"]);
    assert_eq!(
        words(&rt, "src/b.ts"),
        ["b.ts", "src", "Deleted", "Modified"]
    );
    assert!(is_selected(&rt, &file_key("a.ts")), "the first one");
    click(&mut rt, ACCEPT_YOURS);
    assert_eq!(host.take_ran(), [ACCEPT_YOURS]);
    run(&mut rt, ACCEPT_YOURS);
    assert_eq!(source.take_log(), ["accept Yours a.ts"]);

    click(&mut rt, &file_key("src/b.ts"));
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Down,
        mods: shift,
    });
    settle(&mut rt, 2);
    run(&mut rt, ACCEPT_THEIRS);
    assert_eq!(source.take_log(), ["accept Theirs src/b.ts src/c.ts"]);
}

/// GT-150: a press with Cmd selects one more file, or leaves out one that is selected.
#[test]
fn g20_gt150_a_press_leaves_a_file_out() {
    let (mut rt, _, source) = open(of_a_merge(&three()));
    let cmd = Mods {
        cmd: true,
        logo: cfg!(target_os = "macos"),
        ctrl: cfg!(not(target_os = "macos")),
        ..Mods::NONE
    };
    let mut press_with_cmd = |path: &str| {
        rt.physical_input(PhysicalInput::Modifiers(cmd));
        click(&mut rt, &file_key(path));
        rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
        settle(&mut rt, 2);
        ["a.ts", "src/b.ts", "src/c.ts"].map(|path| is_selected(&rt, &file_key(path)))
    };
    assert_eq!(press_with_cmd("src/c.ts"), [true, false, true]);
    assert_eq!(press_with_cmd("a.ts"), [false, false, true]);
    run(&mut rt, ACCEPT_THEIRS);
    assert_eq!(source.take_log(), ["accept Theirs src/c.ts"]);
}

/// GT-150: the window that opens without a conflict stays: only one whose conflicts are over goes.
#[test]
fn g20_gt150_a_window_without_conflicts_stays() {
    let (mut rt, _, source) = open(Conflicts::default());
    settle(&mut rt, 5);
    assert!(source.take_log().is_empty());
}

/// GT-150: two presses and Enter open the merge of a file; a file that a side deleted has nothing to merge.
#[test]
fn g20_gt150_the_merge_of_a_file_opens() {
    let (mut rt, _, source) = open(of_a_merge(&three()));
    double_click(&mut rt, &file_key("src/c.ts"));
    assert_eq!(source.take_log(), ["merge src/c.ts"]);
    focus(&mut rt, FILES);
    press(&mut rt, Key::Up);
    assert!(is_selected(&rt, &file_key("src/b.ts")));
    assert!(is_off(&rt, MERGE_FILE), "yours is deleted");
    press(&mut rt, Key::Enter);
    assert!(source.take_log().is_empty());
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Enter);
    assert_eq!(source.take_log(), ["merge a.ts"]);
}

/// GT-150: Group by directory puts the files under their directories.
#[test]
fn g20_gt150_the_files_by_directories() {
    let (mut rt, _, _) = open(of_a_merge(&three()));
    assert!(found(&rt, &directory_key("src")).is_none());
    run(&mut rt, GROUP);
    let top = |rt: &Runtime<Stage>, key: &str| found(rt, key).expect(key).rect[1];
    let keys = [
        directory_key(""),
        file_key("a.ts"),
        directory_key("src"),
        file_key("src/b.ts"),
        file_key("src/c.ts"),
    ];
    let tops = keys.map(|key| top(&rt, &key));
    assert!(tops.is_sorted(), "{tops:?}");
    let named = rt.elements().into_iter();
    let named = named.filter(|it| it.key.as_deref() == Some(&*directory_key("src")));
    assert_eq!(named.count(), 1, "once for both files");
    let row = found(&rt, &file_key("src/b.ts")).unwrap();
    assert_eq!(words_of(&rt, &row), ["b.ts", "Deleted", "Modified"]);
    click(&mut rt, GROUP);
    assert!(found(&rt, &directory_key("src")).is_none());
}

/// GT-150, GT-156: Continue waits for the last conflict, Skip Commit is there where commits are put one after another, and
/// the window goes when the operation is over.
#[test]
fn g20_gt156_the_operation_that_waits() {
    let (mut rt, host, source) = open(of_a_merge(&three()));
    assert!(is_off(&rt, CONTINUE) && !is_off(&rt, ABORT));
    assert!(found(&rt, SKIP).is_none(), "a merge has one commit");
    *source.conflicts.lock().unwrap() = Ok(Conflicts {
        files: Vec::new(),
        waits: Some(InProgress::Rebase),
    });
    source.changes.everything();
    wait_until(&mut rt, "no conflict", |rt| {
        label(rt, SAYS).as_deref() == Some("Rebase: no file has a conflict any more")
    });
    for command in [SKIP, CONTINUE] {
        click(&mut rt, command);
    }
    assert_eq!(host.take_ran(), [SKIP, CONTINUE]);
    assert!(source.take_log().is_empty());
    *source.conflicts.lock().unwrap() = Ok(Conflicts::default());
    source.changes.everything();
    wait_until(&mut rt, "the window goes", |_| {
        source
            .log
            .lock()
            .unwrap()
            .contains(&"close the window".into())
    });
}

/// GT-150: a stash that came back has conflicts and no operation; what cannot be read is said.
#[test]
fn g20_gt150_the_conflicts_of_a_stash() {
    let (mut rt, _, source) = open(Conflicts {
        files: vec![file("a.ts", Did::Modified, Did::Modified)],
        waits: None,
    });
    assert_eq!(
        label(&rt, SAYS).as_deref(),
        Some("Unstash: 1 file has a conflict")
    );
    assert!(found(&rt, CONTINUE).is_none());
    *source.conflicts.lock().unwrap() = Err(Problem::Unreadable("broken".into()));
    source.changes.everything();
    wait_until(&mut rt, "the reason", |rt| {
        label(rt, SAYS).is_some_and(|says| says.contains("broken"))
    });
    assert!(source.take_log().is_empty(), "the window stays");
}
